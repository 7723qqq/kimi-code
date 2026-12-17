/! Browser bridge: JS snippets injected into the webview + record projection.

fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn bridge_ok(op: &str, fields: Value) -> Value {
    let mut m = json!({ "ok": true, "operation": op });
    if let Some(obj) = fields.as_object() {
        for (k, v) in obj {
            m.as_object_mut().unwrap().insert(k.clone(), v.clone());
        }
    }
    m
}

fn bridge_err(op: &str, code: &str, message: &str) -> Value {
    json!({ "ok": false, "operation": op, "error": { "code": code, "message": message } })
}

fn bounded_browser_string(value: &Value, max_chars: usize) -> Option<String> {
    value
        .as_str()
        .filter(|s| s.chars().count() <= max_chars)
        .map(|s| s.to_string())
}

fn project_browser_history_entry(value: &Value) -> Option<Value> {
    let obj = value.as_object()?;
    let id = bounded_browser_string(obj.get("id")?, 128)?;
    let url = bounded_browser_string(obj.get("url")?, 4096)?;
    let title = bounded_browser_string(obj.get("title")?, 512)?;
    let visited_at = obj.get("visitedAt")?.as_f64().filter(|n| n.is_finite())?;
    let mut out = json!({
        "id": id,
        "url": url,
        "title": title,
        "visitedAt": visited_at,
    });
    if let Some(favicon_raw) = obj.get("favicon") {
        if let Some(favicon) = persistable_browser_favicon(favicon_raw) {
            out.as_object_mut()?.insert("favicon".to_string(), Value::String(favicon));
        }
    }
    Some(out)
}

fn project_browser_download_entry(value: &Value) -> Option<Value> {
    let obj = value.as_object()?;
    let id = bounded_browser_string(obj.get("id")?, 128)?;
    let url = bounded_browser_string(obj.get("url")?, 4096)?;
    let filename = bounded_browser_string(obj.get("filename")?, 512)?;
    let state = obj.get("state")?.as_str()?;
    if !["progressing", "completed", "cancelled", "interrupted"].contains(&state) {
        return None;
    }
    let started_at = obj.get("startedAt")?.as_f64().filter(|n| n.is_finite())?;
    let received = obj.get("receivedBytes")?.as_f64().filter(|n| n.is_finite())?;
    let total = obj.get("totalBytes")?.as_f64().filter(|n| n.is_finite())?;
    let url_truncated_in = match obj.get("urlTruncated") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let save_path = match obj.get("savePath") {
        None => None,
        Some(v) => Some(bounded_browser_string(v, 4096)?),
    };
    let path_truncated_in = match obj.get("pathTruncated") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let ended_at = match obj.get("endedAt") {
        None => None,
        Some(v) => Some(v.as_f64().filter(|n| n.is_finite())?),
    };
    let resume = match obj.get("resume") {
        None => None,
        Some(v) => {
            let resume_obj = v.as_object()?;
            let chain = resume_obj.get("urlChain")?.as_array()?;
            if chain.is_empty() || chain.len() > 8 {
                return None;
            }
            let mut normalized = serde_json::Map::new();
            let mut urls = Vec::new();
            for item in chain {
                urls.push(Value::String(bounded_browser_string(item, 4096)?));
            }
            normalized.insert("urlChain".to_string(), Value::Array(urls));
            for (key, max) in [("mimeType", 256usize), ("eTag", 1024), ("lastModified", 256)] {
                if let Some(raw) = resume_obj.get(key) {
                    normalized.insert(key.to_string(), Value::String(bounded_browser_string(raw, max)?));
                }
            }
            Some(Value::Object(normalized))
        }
    };
    let url_at_cap = url.chars().count() >= 4096;
    let url_cut = url_truncated_in.unwrap_or(url_at_cap);
    let path_at_cap = save_path
        .as_ref()
        .map(|p| p.chars().count() >= 4096)
        .unwrap_or(false);
    let path_cut = path_truncated_in.unwrap_or(path_at_cap);
    let mut out = json!({
        "id": id,
        "url": url,
        "filename": filename,
        "state": state,
        "startedAt": started_at,
        "receivedBytes": received,
        "totalBytes": total,
    });
    let out_obj = out.as_object_mut()?;
    if url_cut || url_at_cap {
        out_obj.insert("urlTruncated".to_string(), Value::Bool(url_cut));
    }
    if let Some(path) = save_path {
        out_obj.insert("savePath".to_string(), Value::String(path));
    }
    if path_cut || path_at_cap {
        out_obj.insert("pathTruncated".to_string(), Value::Bool(path_cut));
    }
    if let Some(ended) = ended_at {
        out_obj.insert("endedAt".to_string(), json!(ended));
    }
    if let Some(resume_value) = resume {
        out_obj.insert("resume".to_string(), resume_value);
    }
    Some(out)
}

fn bounded_browser_records(values: &[Value], history: bool) -> Value {
    let (limit, max_bytes) = if history {
        (200usize, 384 * 1024usize)
    } else {
        (100usize, 128 * 1024usize)
    };
    let mut records: Vec<Value> = Vec::new();
    let mut bytes = 2usize;
    for value in values {
        if records.len() >= limit {
            break;
        }
        let Some(record) = (if history {
            project_browser_history_entry(value)
        } else {
            project_browser_download_entry(value)
        }) else {
            continue;
        };
        let record_bytes = serde_json::to_string(&record)
            .map(|text| text.len() + 1)
            .unwrap_or(usize::MAX);
        if bytes + record_bytes > max_bytes {
            break;
        }
        bytes += record_bytes;
        records.push(record);
    }
    Value::Array(records)
}

fn bridge_read_ui_records(history: bool) -> Value {
    let Some(path) = electron_ui_state_path() else {
        return json!([]);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return json!([]);
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return json!([]);
    };
    let key = if history { "browserHistory" } else { "browserDownloads" };
    let arr = v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    bounded_browser_records(&arr, history)
}

const BRIDGE_SEMANTICS_JS: &str = r#"function __semantics(tokens){function isSensitive(el){var ac=(el.getAttribute('autocomplete')||'').trim().toLowerCase().split(/\s+/);if(ac.some(function(t){return tokens.indexOf(t)>=0;}))return true;return el.tagName==='INPUT'&&(el.getAttribute('type')||'text').trim().toLowerCase()==='password';}function textOf(el){return ((el.innerText||el.textContent||'').replace(/\s+/g,' ').trim());}function roleOf(el){var ex=el.getAttribute('role');if(ex)return ex;var tag=el.tagName.toLowerCase();if(tag==='a')return 'link';if(tag==='button')return 'button';if(tag==='select')return 'combobox';if(tag==='textarea')return 'textbox';if(/^h[1-6]$/.test(tag))return 'heading';if(tag==='input'){var ty=(el.getAttribute('type')||'text').toLowerCase();if(ty==='checkbox'||ty==='radio')return ty;if(ty==='button'||ty==='submit'||ty==='reset')return 'button';if(ty==='range')return 'slider';if(ty==='search')return el.list?'combobox':'searchbox';if(ty==='number')return 'spinbutton';return 'textbox';}return el.isContentEditable?'textbox':'generic';}function nameOf(el){var lb=el.getAttribute('aria-labelledby');if(lb){var lab=lb.split(/\s+/).map(function(id){var n=document.getElementById(id);return n?n.textContent||'':'';}).join(' ').replace(/\s+/g,' ').trim();if(lab)return lab;}var direct=el.getAttribute('aria-label')||el.getAttribute('alt')||el.getAttribute('title');if(direct)return direct.trim();var labels=el.labels;if(labels&&labels.length){var lt=[].slice.call(labels).map(textOf).join(' ').trim();if(lt)return lt;}return (el.getAttribute('placeholder')||(isSensitive(el)?'':textOf(el))).trim();}return {isSensitive:isSensitive,textOf:textOf,roleOf:roleOf,nameOf:nameOf};}"#;

const BRIDGE_SENSITIVE_TOKENS_JSON: &str = r#"["current-password","new-password","one-time-code","cc-number","cc-csc"]"#;

const BRIDGE_COLLECT_TEXT_JS: &str = r#"function __collectText(scope){
var root=scope.selector?document.querySelector(scope.selector):document.body;

fn bridge_text_script(scope_kind: &str, selector: Option<&str>) -> String {
    let sel_json = match selector {
        Some(s) => serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()),
        None => "null".to_string(),
    };
    format!(
        "(function(){{{collect}\nvar __r=__collectText({{kind:{kind_json},selector:{sel_json}}});__r.title=document.title;return JSON.stringify(__r);}})()",
        collect = BRIDGE_COLLECT_TEXT_JS,
        kind_json = serde_json::to_string(scope_kind).unwrap_or_else(|_| "\"document\"".to_string()),
        sel_json = sel_json,
    )
}

fn bridge_wait_script(condition: Value) -> String {
    let kind = condition.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    match kind.as_str() {
        "text" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{{collect}\nvar condition={cond_json};var snapshot=__collectText({{kind:'document',selector:null}});var texts=[];var lastId='';for(var i=0;i<snapshot.blocks.length;i++){{var b=snapshot.blocks[i];if(lastId===b.id)texts[texts.length-1]+=b.text;else texts.push(b.text);lastId=b.id;}}var found=texts.find(function(t){{return condition.match==='exact'?t===condition.text:t.indexOf(condition.text)>=0;}});var matched=condition.state==='present'?found!==undefined:found===undefined&&!snapshot.scanTruncated;return JSON.stringify({{matched:matched,evidence:{{kind:'text',value:(found!==undefined?found:(texts[0]||'')).slice(0,512),count:found===undefined?0:1,scanTruncated:snapshot.scanTruncated}}}});}})()",
                collect = BRIDGE_COLLECT_TEXT_JS,
                cond_json = cond_json,
            )
        }
        "url" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{var condition={cond_json};var url=location.href;var matched=condition.match==='exact'?url===condition.value:url.startsWith(condition.value);return JSON.stringify({{matched:matched,evidence:{{kind:'url',value:url.slice(0,512)}}}});}})()",
                cond_json = cond_json,
            )
        }
        "element" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{{sem}\nvar __sem=__semantics({tokens});var condition={cond_json};var count=0;var visible=0;var enabled=0;var scanned=0;var scanTruncated=false;var name='';function visit(root){{var walker=document.createTreeWalker(root,1);var node;while((node=walker.nextNode())){{if(++scanned>10000){{scanTruncated=true;return;}}var element=node;if(__sem.roleOf(element)===condition.locator.role){{var candidate=__sem.nameOf(element);var wanted=condition.locator.name;if(wanted===undefined||(condition.locator.exact!==false?candidate===wanted:candidate.indexOf(wanted)>=0)){{count++;var style=getComputedStyle(element);var rect=element.getBoundingClientRect();var shown=style.display!=='none'&&style.visibility!=='hidden'&&style.visibility!=='collapse'&&rect.width>0&&rect.height>0&&element.getClientRects().length>0;if(shown){{visible++;name=candidate;if(!element.matches(':disabled')&&element.getAttribute('aria-disabled')!=='true')enabled++;}}}}if(element.shadowRoot)visit(element.shadowRoot);if(scanTruncated)return;}}}}visit(document);var matched=condition.state==='hidden'?visible===0&&!scanTruncated:condition.state==='enabled'?enabled>0:visible>0;return JSON.stringify({{matched:matched,evidence:{{kind:'element',value:name.slice(0,512),count:count,scanTruncated:scanTruncated}}}});}})()",
                sem = BRIDGE_SEMANTICS_JS,
                tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
                cond_json = cond_json,
            )
        }
        _ => "(function(){return JSON.stringify({matched:false,count:0});})()".to_string(),
    }
}

fn bridge_elements_script(input: &Value) -> String {
    let scope = input
        .get("scope")
        .and_then(|s| s.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("viewport")
        .to_string();
    let filter_role = input
        .get("filter")
        .and_then(|f| f.get("role"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let filter_text = input
        .get("filter")
        .and_then(|f| f.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __scope={scope_json};var __filterRole={role_json};var __filterText={text_json};\nfunction __sel(el){{var parts=[];var n=el;while(n&&n.nodeType===1){{var tag=n.tagName.toLowerCase();if(n.id){{parts.unshift(tag+'#'+CSS.escape(n.id));break;}}var idx=1;var s=n;while((s=s.previousElementSibling)!=null){{if(s.tagName===n.tagName)idx++;}}parts.unshift(tag+':nth-of-type('+idx+')');n=n.parentElement;}}return parts.join(' > ');}}\nvar scanned=0;var scanTruncated=false;var candidates=[];var seen=new Set();var deadline=performance.now()+100;var roots=[document];\nwhile(roots.length>0&&!scanTruncated){{var walker=document.createTreeWalker(roots.pop(),1);var element;while((element=walker.nextNode())!==null){{if(++scanned>10000||performance.now()>=deadline){{scanTruncated=true;break;}}if((element.matches('a[href],button,input,select,textarea,[role],[contenteditable=\"\"],[contenteditable=\"true\"],[tabindex],[onclick]')||(element.children.length===0&&getComputedStyle(element).cursor==='pointer'))&&!seen.has(element)){{seen.add(element);candidates.push(element);}}if(element.shadowRoot)roots.push(element.shadowRoot);}}}}\nvar transparency=new Map();function transparent(node){{if(!node)return false;if(transparency.has(node))return transparency.get(node);var v=Number(getComputedStyle(node).opacity)===0||transparent(node.parentElement||(node.getRootNode()&&node.getRootNode().host));transparency.set(node,v);return v;}}\nfunction rendered(el){{var st=getComputedStyle(el);if(st.display==='none'||st.visibility==='hidden'||st.visibility==='collapse')return false;if(transparent(el))return false;return el.getClientRects().length>0;}}\nvar elements=[];\nfor(var ci=0;ci<candidates.length;ci++){{if(performance.now()>=deadline){{scanTruncated=true;break;}}var el=candidates[ci];if(!rendered(el))continue;var rect=el.getBoundingClientRect();var inViewport=rect.bottom>0&&rect.right>0&&rect.top<innerHeight&&rect.left<innerWidth;if(__scope==='viewport'&&!inViewport)continue;var role=__sem.roleOf(el);var sensitive=__sem.isSensitive(el);var name=__sem.nameOf(el).slice(0,500);var text=sensitive?'':__sem.textOf(el).slice(0,1000);if(__filterRole&&role!==__filterRole)continue;if(__filterText&&name.indexOf(__filterText)<0&&text.indexOf(__filterText)<0)continue;if(elements.length>=2000){{scanTruncated=true;break;}}var item={{ref:'e'+(elements.length+1),role:role,name:name,text:text||undefined,value:!sensitive&&typeof el.value==='string'?el.value.slice(0,1000):undefined,disabled:('disabled' in el)?(Boolean(el.disabled)||el.matches(':disabled')):undefined,checked:('checked' in el)?Boolean(el.checked):undefined,selected:('selected' in el)?Boolean(el.selected):undefined,expanded:el.getAttribute('aria-expanded')===null?undefined:el.getAttribute('aria-expanded')==='true',inViewport:inViewport,bounds:{{x:rect.x,y:rect.y,width:rect.width,height:rect.height}},_sel:__sel(el)}};for(var k of Object.keys(item))if(item[k]===undefined)delete item[k];elements.push(item);}}\nreturn JSON.stringify({{elements:elements,total:elements.length,scanTruncated:scanTruncated,title:document.title}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        scope_json = serde_json::to_string(&scope).unwrap_or_else(|_| "\"viewport\"".to_string()),
        role_json = serde_json::to_string(&filter_role).unwrap_or_else(|_| "\"\"".to_string()),
        text_json = serde_json::to_string(&filter_text).unwrap_or_else(|_| "\"\"".to_string()),
    )
}

fn bridge_element_script(input: &Value, op: &str, selector: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "null".to_string());
    let text = input.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".to_string());
    let action_js: String = match op {
        "page.element.click" => "dispatchClick(point);".to_string(),
        "page.element.hover" => "dispatchHover(point);".to_string(),
        "page.element.fill" => format!(
            "if(!editable())return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element does not accept text.'}});if(element.readOnly||!focusTarget())return notInteractable('The element cannot receive text input.');setText({text_json});"
        ),
        "page.element.type_text" => format!(
            "if(!editable())return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element does not accept text.'}});if(element.readOnly||!focusTarget())return notInteractable('The element cannot receive text input.');appendText({text_json});"
        ),
        "page.element.press_key" => {
            let keys = input.get("keys").cloned().unwrap_or(Value::Null);
            let keys_json = match &keys {
                Value::Array(_) => keys.to_string(),
                Value::String(s) => serde_json::to_string(&vec![s.clone()]).unwrap_or_else(|_| "[]".to_string()),
                _ => "[]".to_string(),
            };
            format!(
                "if(!focusTarget())return notInteractable('The element could not receive keyboard focus.');dispatchKeys({keys_json},element);"
            )
        }
        "page.element.select_option" => {
            let value = input.get("value").and_then(Value::as_str).unwrap_or("");
            let label = input.get("label").and_then(Value::as_str).unwrap_or("");
            let index = input.get("index").and_then(Value::as_i64);
            format!(
                "if(!(element instanceof HTMLSelectElement))return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element is not a select.'}});var opts=[].slice.call(element.options);var option=null;if({value_json}!==null&&{value_json}!==undefined)option=opts.find(function(o){{return o.value==={value_json};}});else if({label_json})option=opts.find(function(o){{return o.label==={label_json}||o.text==={label_json};}});else if({index_json}!==null)option=opts[{index_json}];if(!option)return JSON.stringify({{error:'x',code:'ELEMENT_NOT_FOUND',message:'The select option was not found.'}});if(option.disabled||(option.closest('optgroup')&&option.closest('optgroup').disabled))return notInteractable('The select option is disabled.');element.selectedIndex=option.index;element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));if(element.options[element.selectedIndex]!==option)return notInteractable('The page changed the selection back after the option was selected.');",
                value_json = match input.get("value") {
                    Some(Value::String(s)) => serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()),
                    _ => "null".to_string(),
                },
                label_json = serde_json::to_string(label).unwrap_or_else(|_| "\"\"".to_string()),
                index_json = match index {
                    Some(i) => i.to_string(),
                    None => "null".to_string(),
                },
            )
        }
        "page.element.set_checked" => {
            let checked = input.get("checked").and_then(Value::as_bool).unwrap_or(false);
            format!(
                "if(!(element instanceof HTMLInputElement)||(element.type!=='checkbox'&&element.type!=='radio'))return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element is not checkable.'}});if(element.checked!=={checked}){{dispatchClick(point);if(element.checked!=={checked})return notInteractable('The control did not reach the requested checked state.');}}"
            )
        }
        "page.element.scroll_into_view" => "element.scrollIntoView({block:'center',inline:'center',behavior:'instant'});".to_string(),
        _ => String::new(),
    };
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var element=document.querySelector({sel_json});if(!element||!element.isConnected)return JSON.stringify({{error:'x',code:'STALE_ELEMENT',message:'The element is no longer connected.'}});function belongs(node){{for(var n=node;n;n=n.parentElement||(n.getRootNode()&&n.getRootNode().host))if(n===element)return true;return false;}}function hitAt(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}}function describeOccluder(node){{try{{if(!node||typeof node.tagName!=='string')return null;var parts=[node.tagName.toLowerCase()];var id=node.getAttribute('id');if(id)parts.push('id='+JSON.stringify(id.length>40?id.slice(0,39)+'…':id));var cn=node.getAttribute('class');if(cn&&cn.trim())parts.push('class='+JSON.stringify(cn.trim().split(/\\s+/).slice(0,3).join(' ').slice(0,60)));var role=__sem.roleOf(node);if(role&&role!=='generic')parts.push('role='+JSON.stringify(role.slice(0,30)));var label='<'+parts.join(' ')+'>';var nm=__sem.isSensitive(node)?'':__sem.nameOf(node);return nm?label+' '+JSON.stringify(nm.slice(0,40)):label;}}catch(e){{return null;}}}}\nfunction reachPoint(){{element.scrollIntoView({{block:'center',inline:'center',behavior:'instant'}});var rect=element.getBoundingClientRect();var left=Math.max(0,rect.left),right=Math.min(innerWidth,rect.right),top=Math.max(0,rect.top),bottom=Math.min(innerHeight,rect.bottom);if(right<=left||bottom<=top)return {{point:null,visible:false}};var fractions=[[0.5,0.5],[0.5,0.15],[0.5,0.85],[0.15,0.5],[0.85,0.5],[0.15,0.15],[0.85,0.15],[0.15,0.85],[0.85,0.85]];var occluder=null;for(var i=0;i<fractions.length;i++){{var pt={{x:left+(right-left)*fractions[i][0],y:top+(bottom-top)*fractions[i][1]}};var hit=hitAt(pt.x,pt.y);if(belongs(hit))return {{point:pt,visible:true}};if(!occluder&&hit)occluder=hit;}}return {{point:null,visible:true,occluder:occluder}};}}\nfunction notInteractable(message){{return JSON.stringify({{error:'x',code:'ELEMENT_NOT_INTERACTABLE',message:message}});}}\nfunction focusTarget(){{if(typeof element.focus!=='function')return false;element.focus({{preventScroll:true}});var active=document.activeElement;while(active&&active.shadowRoot&&active.shadowRoot.activeElement)active=active.shadowRoot.activeElement;return active===element;}}\nfunction editable(){{var types=['text','search','url','tel','email','password','number'];return (element instanceof HTMLInputElement&&types.indexOf(element.type)>=0)||element instanceof HTMLTextAreaElement||element.isContentEditable;}}\nfunction setText(v){{if(element.isContentEditable){{element.textContent=v;}}else{{var proto=element instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;var setter=Object.getOwnPropertyDescriptor(proto,'value').set;if(setter)setter.call(element,v);else element.value=v;}}element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));}}\nfunction appendText(v){{if(element.isContentEditable){{document.execCommand('insertText',false,v);}}else{{var proto=element instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;var setter=Object.getOwnPropertyDescriptor(proto,'value').set;var nv=element.value+v;if(setter)setter.call(element,nv);else element.value=nv;}}element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));}}\nfunction dispatchKeys(keys,target){{var k=keys[0]||'';var keyName=k.length===1?k:(k==='enter'?'Enter':k==='escape'?'Escape':k==='tab'?'Tab':k==='backspace'?'Backspace':k==='delete'?'Delete':k==='arrowup'?'ArrowUp':k==='arrowdown'?'ArrowDown':k==='arrowleft'?'ArrowLeft':k==='arrowright'?'ArrowRight':k);['keydown','keypress','keyup'].forEach(function(t){{target.dispatchEvent(new KeyboardEvent(t,{{key:keyName,bubbles:true,cancelable:true}}));}});}}\nfunction dispatchClick(point){{var opts={{bubbles:true,cancelable:true,clientX:point.x,clientY:point.y,button:0,buttons:0}};['pointerdown','mousedown','pointerup','mouseup','click'].forEach(function(t){{try{{element.dispatchEvent(new PointerEvent(t,opts));}}catch(e){{element.dispatchEvent(new MouseEvent(t,opts));}}}});try{{element.click();}}catch(e){{}}}}\nfunction dispatchHover(point){{var opts={{bubbles:true,cancelable:true,clientX:point.x,clientY:point.y}};['mouseover','mouseenter','mousemove'].forEach(function(t){{try{{element.dispatchEvent(new PointerEvent(t,opts));}}catch(e){{element.dispatchEvent(new MouseEvent(t,opts));}}}});}}\nif('disabled' in element&&(element.disabled||element.matches(':disabled')))return JSON.stringify({{error:'x',code:'ELEMENT_NOT_INTERACTABLE',message:'The element is disabled.'}});\nvar point=null;\nif({op_json}==='page.element.scroll_into_view'){{element.scrollIntoView({{block:'center',inline:'center',behavior:'instant'}});return JSON.stringify({{ok:true}});}}\nvar reach=reachPoint();\nif(!reach.point){{var covering=reach.visible?describeOccluder(reach.occluder):null;return notInteractable(covering?('The element is covered by '+covering+' at its visible bounds.'):('The element cannot be reached at its visible bounds.'));}}\npoint=reach.point;\n{action_js}\nreturn JSON.stringify({{ok:true,point:point}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        sel_json = sel_json,
        op_json = serde_json::to_string(op).unwrap_or_else(|_| "\"\"".to_string()),
        action_js = action_js,
    )
}

fn bridge_visual_point_script(input: &Value, op: &str, css_x: f64, css_y: f64, target_sel: Option<&str>) -> String {
    let x_json = serde_json::to_string(&css_x).unwrap_or_else(|_| "0".to_string());
    let y_json = serde_json::to_string(&css_y).unwrap_or_else(|_| "0".to_string());
    let guard = match target_sel {
        Some(sel) => {
            let sel_json = serde_json::to_string(sel).unwrap_or_else(|_| "null".to_string());
            format!(
                "var __target=document.querySelector({sel_json});function __belongs(node){{for(var n=node;n;n=n.parentElement||(n.getRootNode()&&n.getRootNode().host))if(n===__target)return true;return false;}}if(!__target||!__belongs(__hit))return JSON.stringify({{error:'guard',code:'ELEMENT_NOT_INTERACTABLE',message:'The detected target changed or became obscured before the click. Observe again.'}});var el=__target;"
            )
        }
        None => "var el=__hit;".to_string(),
    };
    let action = if op == "page.visual.hover" {
        "['mouseover','mouseenter','mousemove'].forEach(function(t){try{el.dispatchEvent(new PointerEvent(t,opts));}catch(e){el.dispatchEvent(new MouseEvent(t,opts));}});"
    } else {
        "['pointerdown','mousedown','pointerup','mouseup','click'].forEach(function(t){try{el.dispatchEvent(new PointerEvent(t,opts));}catch(e){el.dispatchEvent(new MouseEvent(t,opts));}});try{el.click();}catch(e){}"
    };
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __hit=(function(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}})({x_json},{y_json});{guard}var info={{hit:!!el}};if(el){{info.tagName=el.tagName;info.role=__sem.roleOf(el);info.name=__sem.nameOf(el).slice(0,160);var r=el.getBoundingClientRect();info.bounds={{x:r.x,y:r.y,width:r.width,height:r.height}};info.classes=[].slice.call(el.classList||[]).slice(0,12);info.clickable=true;info.disabled=!!el.disabled;var opts={{bubbles:true,cancelable:true,clientX:{x_json},clientY:{y_json},button:0,buttons:0}};{action}}}return JSON.stringify(info);}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        x_json = x_json,
        y_json = y_json,
        guard = guard,
        action = action,
    )
}

fn bridge_ready_script() -> String {
    "(function(){return JSON.stringify({readyState:document.readyState,title:document.title,url:location.href});})()".to_string()
}

fn bridge_drag_script(points: &[(f64, f64)], step_ms: i64) -> String {
    let pts_json = serde_json::to_string(points).unwrap_or_else(|_| "[]".to_string());
    format!(
        "(async function(){{var pts={pts_json};function sleep(ms){{return new Promise(function(r){{setTimeout(r,ms);}});}}function ev(type,x,y,btn){{var t=document.elementFromPoint(x,y)||document;var opts={{bubbles:true,cancelable:true,clientX:x,clientY:y,button:btn||0,buttons:btn?1:0,pointerId:1}};try{{t.dispatchEvent(new PointerEvent(type,opts));}}catch(e){{t.dispatchEvent(new MouseEvent(type,opts));}}}}var first=pts[0];var last=pts[pts.length-1];ev('pointerover',first[0],first[1],0);ev('mouseover',first[0],first[1],0);ev('pointerdown',first[0],first[1],0);ev('mousedown',first[0],first[1],0);for(var i=1;i<pts.length;i++){{ev('pointermove',pts[i][0],pts[i][1],0);ev('mousemove',pts[i][0],pts[i][1],0);if({step_ms}>0)await sleep({step_ms});}}await sleep(100);ev('pointerup',last[0],last[1],0);ev('mouseup',last[0],last[1],0);ev('click',last[0],last[1],0);return JSON.stringify({{ok:true}});}})()",
        pts_json = pts_json,
        step_ms = step_ms,
    )
}

fn bridge_visual_probe_script(input: &Value, css_x: f64, css_y: f64, radius_css: f64, scale_x: f64, scale_y: f64, elements_snapshot_id: &str) -> String {
    let radius = input.get("radius").and_then(Value::as_f64).unwrap_or(48.0);
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __point={{x:{x},y:{y}}};var __radius={radius_css};var __scale={{x:{sx},y:{sy}}};var __snapId={snap_json};\nfunction __sel(el){{var parts=[];var n=el;while(n&&n.nodeType===1){{var tag=n.tagName.toLowerCase();if(n.id){{parts.unshift(tag+'#'+CSS.escape(n.id));break;}}var idx=1;var s=n;while((s=s.previousElementSibling)!=null){{if(s.tagName===n.tagName)idx++;}}parts.unshift(tag+':nth-of-type('+idx+')');n=n.parentElement;}}return parts.join(' > ');}}\nfunction __parent(node){{return node.parentElement||(node.getRootNode()&&node.getRootNode().host);}}\nfunction __disabled(node){{for(var c=node;c;c=__parent(c)){{if(c.matches(':disabled,[inert],[aria-disabled=\"true\"]'))return true;}}return false;}}\nfunction __visible(node){{for(var c=node;c;c=__parent(c)){{var st=getComputedStyle(c);if(st.display==='none'||st.visibility==='hidden'||st.visibility==='collapse'||Number(st.opacity)===0)return false;}}return true;}}\nfunction __evidence(node){{if(!node||/^(CANVAS|IFRAME|EMBED|OBJECT|BODY|HTML)$/.test(node.tagName))return 'none';if(node.matches('button,a[href],input:not([type=\"hidden\"]),select,textarea,summary,[contenteditable=\"true\"],[contenteditable=\"\"]'))return 'native';if(node.matches('[role=\"button\"],[role=\"link\"],[role=\"checkbox\"],[role=\"radio\"],[role=\"switch\"],[role=\"tab\"],[role=\"menuitem\"],[role=\"option\"],[role=\"combobox\"]'))return 'role';if(node.hasAttribute('onclick'))return 'handler';return getComputedStyle(node).cursor==='pointer'?'pointer':'none';}}\nfunction __deepHit(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}}\nfunction __belongs(node,target){{for(var c=node;c;c=__parent(c))if(c===target)return true;return false;}}\nfunction __owner(node){{var pointer=null;for(var c=node;c;c=__parent(c)){{var hint=__evidence(c);if(hint!=='none'&&hint!=='pointer')return c;if(hint==='pointer'&&!pointer)pointer=c;}}return pointer;}}\nvar __hit=__deepHit(__point.x,__point.y);\nvar __target=__hit&&__visible(__hit)&&!__disabled(__hit)&&!/^(CANVAS|IFRAME|EMBED|OBJECT)$/.test(__hit.tagName)?__owner(__hit):null;\nvar candidates=[];var seen=new Set();\nfunction __add(node){{if(seen.has(node)||!__visible(node))return;seen.add(node);var rect=node.getBoundingClientRect();var style=getComputedStyle(node);if(!rect.width||!rect.height||style.display==='none'||style.visibility==='hidden'||style.visibility==='collapse'||Number(style.opacity)===0)return;var dx=Math.max(rect.left-__point.x,0,__point.x-rect.right)*__scale.x;var dy=Math.max(rect.top-__point.y,0,__point.y-rect.bottom)*__scale.y;var distance=Math.hypot(dx,dy);if(distance>__radius)return;var hint=__evidence(node);var isDisabled=__disabled(node);var clickable=hint!=='none'&&!isDisabled;if(clickable&&hint==='pointer'&&__owner(node)!==node)return;if(!clickable&&hint==='none'&&node!==__hit&&node.children.length>0)return;var cx=Math.max(0,Math.min(innerWidth-1,(rect.left+rect.right)/2));var cy=Math.max(0,Math.min(innerHeight-1,(rect.top+rect.bottom)/2));if(node!==__target&&!__belongs(__deepHit(cx,cy),node))return;var role=(node.getAttribute('role')||(node.tagName==='BUTTON'?'button':node.tagName==='A'?'link':'generic')).slice(0,80);var name=node.getAttribute('aria-label')||node.getAttribute('title')||node.getAttribute('alt')||node.getAttribute('placeholder')||(/^(INPUT|TEXTAREA|SELECT)$/.test(node.tagName)?'':node.textContent||'');candidates.push({{node:node,distance:distance,data:{{tagName:node.tagName.toLowerCase(),role:role,name:name.slice(0,1024).replace(/\\s+/g,' ').trim().slice(0,160),...(node.id?{{id:node.id.slice(0,128)}}:{{}}),classes:[].slice.call(node.classList||[]).slice(0,12).map(function(v){{return v.slice(0,128);}}),clickable:clickable,disabled:isDisabled,evidence:hint,bounds:{{x:rect.x*__scale.x,y:rect.y*__scale.y,width:rect.width*__scale.x,height:rect.height*__scale.y}},_sel:__sel(node)}}}});}}\nif(__target)__add(__target);if(__hit)__add(__hit);var scanned=0;var truncated=false;function __visit(root){{var nodes=root.querySelectorAll('*');for(var i=0;i<nodes.length;i++){{if(++scanned>10000){{truncated=true;return;}}__add(nodes[i]);if(nodes[i].shadowRoot)__visit(nodes[i].shadowRoot);if(truncated)return;}}}}if(!candidates.some(function(it){{return it.node===__target;}}))__visit(document);\ncandidates.sort(function(a,b){{return Number(b.node===__target)-Number(a.node===__target)||Number(b.data.clickable)-Number(a.data.clickable)||a.distance-b.distance;}});\nif(candidates.length>24)truncated=true;\nvar selected=candidates.slice(0,24);\nselected.forEach(function(item,index){{if(item.data.clickable)item.data.ref='e'+(index+1);}});\nvar targetInfo=null;for(var i=0;i<selected.length;i++)if(selected[i].node===__target)targetInfo=selected[i].data;\nvar nearby=targetInfo?[]:selected.map(function(it){{return it.data;}});\nreturn JSON.stringify({{outcome:'no_target',...(targetInfo?{{target:targetInfo}}:{{}}),nearby:nearby,elementsSnapshotId:__snapId,radius:__radius,coordinateSpace:'image',truncated:truncated,needsVisualConfirmation:!targetInfo&&!nearby.some(function(it){{return it.clickable;}}),message:''}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        x = css_x,
        y = css_y,
        radius_css = radius_css,
        sx = scale_x,
        sy = scale_y,
        snap_json = serde_json::to_string(elements_snapshot_id).unwrap_or_else(|_| "\"\"".to_string()),
    )
}

fn bridge_find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn bridge_ok(op: &str, fields: Value) -> Value {
    let mut m = json!({ "ok": true, "operation": op });
    if let Some(obj) = fields.as_object() {
        for (k, v) in obj {
            m.as_object_mut().unwrap().insert(k.clone(), v.clone());
        }
    }
    m
}

fn bridge_err(op: &str, code: &str, message: &str) -> Value {
    json!({ "ok": false, "operation": op, "error": { "code": code, "message": message } })
}

fn bounded_browser_string(value: &Value, max_chars: usize) -> Option<String> {
    value
        .as_str()
        .filter(|s| s.chars().count() <= max_chars)
        .map(|s| s.to_string())
}

fn project_browser_history_entry(value: &Value) -> Option<Value> {
    let obj = value.as_object()?;
    let id = bounded_browser_string(obj.get("id")?, 128)?;
    let url = bounded_browser_string(obj.get("url")?, 4096)?;
    let title = bounded_browser_string(obj.get("title")?, 512)?;
    let visited_at = obj.get("visitedAt")?.as_f64().filter(|n| n.is_finite())?;
    let mut out = json!({
        "id": id,
        "url": url,
        "title": title,
        "visitedAt": visited_at,
    });
    if let Some(favicon_raw) = obj.get("favicon") {
        if let Some(favicon) = persistable_browser_favicon(favicon_raw) {
            out.as_object_mut()?.insert("favicon".to_string(), Value::String(favicon));
        }
    }
    Some(out)
}

fn project_browser_download_entry(value: &Value) -> Option<Value> {
    let obj = value.as_object()?;
    let id = bounded_browser_string(obj.get("id")?, 128)?;
    let url = bounded_browser_string(obj.get("url")?, 4096)?;
    let filename = bounded_browser_string(obj.get("filename")?, 512)?;
    let state = obj.get("state")?.as_str()?;
    if !["progressing", "completed", "cancelled", "interrupted"].contains(&state) {
        return None;
    }
    let started_at = obj.get("startedAt")?.as_f64().filter(|n| n.is_finite())?;
    let received = obj.get("receivedBytes")?.as_f64().filter(|n| n.is_finite())?;
    let total = obj.get("totalBytes")?.as_f64().filter(|n| n.is_finite())?;
    let url_truncated_in = match obj.get("urlTruncated") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let save_path = match obj.get("savePath") {
        None => None,
        Some(v) => Some(bounded_browser_string(v, 4096)?),
    };
    let path_truncated_in = match obj.get("pathTruncated") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let ended_at = match obj.get("endedAt") {
        None => None,
        Some(v) => Some(v.as_f64().filter(|n| n.is_finite())?),
    };
    let resume = match obj.get("resume") {
        None => None,
        Some(v) => {
            let resume_obj = v.as_object()?;
            let chain = resume_obj.get("urlChain")?.as_array()?;
            if chain.is_empty() || chain.len() > 8 {
                return None;
            }
            let mut normalized = serde_json::Map::new();
            let mut urls = Vec::new();
            for item in chain {
                urls.push(Value::String(bounded_browser_string(item, 4096)?));
            }
            normalized.insert("urlChain".to_string(), Value::Array(urls));
            for (key, max) in [("mimeType", 256usize), ("eTag", 1024), ("lastModified", 256)] {
                if let Some(raw) = resume_obj.get(key) {
                    normalized.insert(key.to_string(), Value::String(bounded_browser_string(raw, max)?));
                }
            }
            Some(Value::Object(normalized))
        }
    };
    let url_at_cap = url.chars().count() >= 4096;
    let url_cut = url_truncated_in.unwrap_or(url_at_cap);
    let path_at_cap = save_path
        .as_ref()
        .map(|p| p.chars().count() >= 4096)
        .unwrap_or(false);
    let path_cut = path_truncated_in.unwrap_or(path_at_cap);
    let mut out = json!({
        "id": id,
        "url": url,
        "filename": filename,
        "state": state,
        "startedAt": started_at,
        "receivedBytes": received,
        "totalBytes": total,
    });
    let out_obj = out.as_object_mut()?;
    if url_cut || url_at_cap {
        out_obj.insert("urlTruncated".to_string(), Value::Bool(url_cut));
    }
    if let Some(path) = save_path {
        out_obj.insert("savePath".to_string(), Value::String(path));
    }
    if path_cut || path_at_cap {
        out_obj.insert("pathTruncated".to_string(), Value::Bool(path_cut));
    }
    if let Some(ended) = ended_at {
        out_obj.insert("endedAt".to_string(), json!(ended));
    }
    if let Some(resume_value) = resume {
        out_obj.insert("resume".to_string(), resume_value);
    }
    Some(out)
}

fn bounded_browser_records(values: &[Value], history: bool) -> Value {
    let (limit, max_bytes) = if history {
        (200usize, 384 * 1024usize)
    } else {
        (100usize, 128 * 1024usize)
    };
    let mut records: Vec<Value> = Vec::new();
    let mut bytes = 2usize;
    for value in values {
        if records.len() >= limit {
            break;
        }
        let Some(record) = (if history {
            project_browser_history_entry(value)
        } else {
            project_browser_download_entry(value)
        }) else {
            continue;
        };
        let record_bytes = serde_json::to_string(&record)
            .map(|text| text.len() + 1)
            .unwrap_or(usize::MAX);
        if bytes + record_bytes > max_bytes {
            break;
        }
        bytes += record_bytes;
        records.push(record);
    }
    Value::Array(records)
}

fn bridge_read_ui_records(history: bool) -> Value {
    let Some(path) = electron_ui_state_path() else {
        return json!([]);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return json!([]);
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return json!([]);
    };
    let key = if history { "browserHistory" } else { "browserDownloads" };
    let arr = v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    bounded_browser_records(&arr, history)
}

const BRIDGE_SEMANTICS_JS: &str = r#"function __semantics(tokens){function isSensitive(el){var ac=(el.getAttribute('autocomplete')||'').trim().toLowerCase().split(/\s+/);if(ac.some(function(t){return tokens.indexOf(t)>=0;}))return true;return el.tagName==='INPUT'&&(el.getAttribute('type')||'text').trim().toLowerCase()==='password';}function textOf(el){return ((el.innerText||el.textContent||'').replace(/\s+/g,' ').trim());}function roleOf(el){var ex=el.getAttribute('role');if(ex)return ex;var tag=el.tagName.toLowerCase();if(tag==='a')return 'link';if(tag==='button')return 'button';if(tag==='select')return 'combobox';if(tag==='textarea')return 'textbox';if(/^h[1-6]$/.test(tag))return 'heading';if(tag==='input'){var ty=(el.getAttribute('type')||'text').toLowerCase();if(ty==='checkbox'||ty==='radio')return ty;if(ty==='button'||ty==='submit'||ty==='reset')return 'button';if(ty==='range')return 'slider';if(ty==='search')return el.list?'combobox':'searchbox';if(ty==='number')return 'spinbutton';return 'textbox';}return el.isContentEditable?'textbox':'generic';}function nameOf(el){var lb=el.getAttribute('aria-labelledby');if(lb){var lab=lb.split(/\s+/).map(function(id){var n=document.getElementById(id);return n?n.textContent||'':'';}).join(' ').replace(/\s+/g,' ').trim();if(lab)return lab;}var direct=el.getAttribute('aria-label')||el.getAttribute('alt')||el.getAttribute('title');if(direct)return direct.trim();var labels=el.labels;if(labels&&labels.length){var lt=[].slice.call(labels).map(textOf).join(' ').trim();if(lt)return lt;}return (el.getAttribute('placeholder')||(isSensitive(el)?'':textOf(el))).trim();}return {isSensitive:isSensitive,textOf:textOf,roleOf:roleOf,nameOf:nameOf};}"#;

const BRIDGE_SENSITIVE_TOKENS_JSON: &str = r#"["current-password","new-password","one-time-code","cc-number","cc-csc"]"#;

const BRIDGE_COLLECT_TEXT_JS: &str = r#"function __collectText(scope){
var root=scope.selector?document.querySelector(scope.selector):document.body;

fn bridge_text_script(scope_kind: &str, selector: Option<&str>) -> String {
    let sel_json = match selector {
        Some(s) => serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()),
        None => "null".to_string(),
    };
    format!(
        "(function(){{{collect}\nvar __r=__collectText({{kind:{kind_json},selector:{sel_json}}});__r.title=document.title;return JSON.stringify(__r);}})()",
        collect = BRIDGE_COLLECT_TEXT_JS,
        kind_json = serde_json::to_string(scope_kind).unwrap_or_else(|_| "\"document\"".to_string()),
        sel_json = sel_json,
    )
}

fn bridge_wait_script(condition: Value) -> String {
    let kind = condition.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    match kind.as_str() {
        "text" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{{collect}\nvar condition={cond_json};var snapshot=__collectText({{kind:'document',selector:null}});var texts=[];var lastId='';for(var i=0;i<snapshot.blocks.length;i++){{var b=snapshot.blocks[i];if(lastId===b.id)texts[texts.length-1]+=b.text;else texts.push(b.text);lastId=b.id;}}var found=texts.find(function(t){{return condition.match==='exact'?t===condition.text:t.indexOf(condition.text)>=0;}});var matched=condition.state==='present'?found!==undefined:found===undefined&&!snapshot.scanTruncated;return JSON.stringify({{matched:matched,evidence:{{kind:'text',value:(found!==undefined?found:(texts[0]||'')).slice(0,512),count:found===undefined?0:1,scanTruncated:snapshot.scanTruncated}}}});}})()",
                collect = BRIDGE_COLLECT_TEXT_JS,
                cond_json = cond_json,
            )
        }
        "url" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{var condition={cond_json};var url=location.href;var matched=condition.match==='exact'?url===condition.value:url.startsWith(condition.value);return JSON.stringify({{matched:matched,evidence:{{kind:'url',value:url.slice(0,512)}}}});}})()",
                cond_json = cond_json,
            )
        }
        "element" => {
            let cond_json = serde_json::to_string(&condition).unwrap_or_else(|_| "{}".to_string());
            format!(
                "(function(){{{sem}\nvar __sem=__semantics({tokens});var condition={cond_json};var count=0;var visible=0;var enabled=0;var scanned=0;var scanTruncated=false;var name='';function visit(root){{var walker=document.createTreeWalker(root,1);var node;while((node=walker.nextNode())){{if(++scanned>10000){{scanTruncated=true;return;}}var element=node;if(__sem.roleOf(element)===condition.locator.role){{var candidate=__sem.nameOf(element);var wanted=condition.locator.name;if(wanted===undefined||(condition.locator.exact!==false?candidate===wanted:candidate.indexOf(wanted)>=0)){{count++;var style=getComputedStyle(element);var rect=element.getBoundingClientRect();var shown=style.display!=='none'&&style.visibility!=='hidden'&&style.visibility!=='collapse'&&rect.width>0&&rect.height>0&&element.getClientRects().length>0;if(shown){{visible++;name=candidate;if(!element.matches(':disabled')&&element.getAttribute('aria-disabled')!=='true')enabled++;}}}}if(element.shadowRoot)visit(element.shadowRoot);if(scanTruncated)return;}}}}visit(document);var matched=condition.state==='hidden'?visible===0&&!scanTruncated:condition.state==='enabled'?enabled>0:visible>0;return JSON.stringify({{matched:matched,evidence:{{kind:'element',value:name.slice(0,512),count:count,scanTruncated:scanTruncated}}}});}})()",
                sem = BRIDGE_SEMANTICS_JS,
                tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
                cond_json = cond_json,
            )
        }
        _ => "(function(){return JSON.stringify({matched:false,count:0});})()".to_string(),
    }
}

fn bridge_elements_script(input: &Value) -> String {
    let scope = input
        .get("scope")
        .and_then(|s| s.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("viewport")
        .to_string();
    let filter_role = input
        .get("filter")
        .and_then(|f| f.get("role"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let filter_text = input
        .get("filter")
        .and_then(|f| f.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __scope={scope_json};var __filterRole={role_json};var __filterText={text_json};\nfunction __sel(el){{var parts=[];var n=el;while(n&&n.nodeType===1){{var tag=n.tagName.toLowerCase();if(n.id){{parts.unshift(tag+'#'+CSS.escape(n.id));break;}}var idx=1;var s=n;while((s=s.previousElementSibling)!=null){{if(s.tagName===n.tagName)idx++;}}parts.unshift(tag+':nth-of-type('+idx+')');n=n.parentElement;}}return parts.join(' > ');}}\nvar scanned=0;var scanTruncated=false;var candidates=[];var seen=new Set();var deadline=performance.now()+100;var roots=[document];\nwhile(roots.length>0&&!scanTruncated){{var walker=document.createTreeWalker(roots.pop(),1);var element;while((element=walker.nextNode())!==null){{if(++scanned>10000||performance.now()>=deadline){{scanTruncated=true;break;}}if((element.matches('a[href],button,input,select,textarea,[role],[contenteditable=\"\"],[contenteditable=\"true\"],[tabindex],[onclick]')||(element.children.length===0&&getComputedStyle(element).cursor==='pointer'))&&!seen.has(element)){{seen.add(element);candidates.push(element);}}if(element.shadowRoot)roots.push(element.shadowRoot);}}}}\nvar transparency=new Map();function transparent(node){{if(!node)return false;if(transparency.has(node))return transparency.get(node);var v=Number(getComputedStyle(node).opacity)===0||transparent(node.parentElement||(node.getRootNode()&&node.getRootNode().host));transparency.set(node,v);return v;}}\nfunction rendered(el){{var st=getComputedStyle(el);if(st.display==='none'||st.visibility==='hidden'||st.visibility==='collapse')return false;if(transparent(el))return false;return el.getClientRects().length>0;}}\nvar elements=[];\nfor(var ci=0;ci<candidates.length;ci++){{if(performance.now()>=deadline){{scanTruncated=true;break;}}var el=candidates[ci];if(!rendered(el))continue;var rect=el.getBoundingClientRect();var inViewport=rect.bottom>0&&rect.right>0&&rect.top<innerHeight&&rect.left<innerWidth;if(__scope==='viewport'&&!inViewport)continue;var role=__sem.roleOf(el);var sensitive=__sem.isSensitive(el);var name=__sem.nameOf(el).slice(0,500);var text=sensitive?'':__sem.textOf(el).slice(0,1000);if(__filterRole&&role!==__filterRole)continue;if(__filterText&&name.indexOf(__filterText)<0&&text.indexOf(__filterText)<0)continue;if(elements.length>=2000){{scanTruncated=true;break;}}var item={{ref:'e'+(elements.length+1),role:role,name:name,text:text||undefined,value:!sensitive&&typeof el.value==='string'?el.value.slice(0,1000):undefined,disabled:('disabled' in el)?(Boolean(el.disabled)||el.matches(':disabled')):undefined,checked:('checked' in el)?Boolean(el.checked):undefined,selected:('selected' in el)?Boolean(el.selected):undefined,expanded:el.getAttribute('aria-expanded')===null?undefined:el.getAttribute('aria-expanded')==='true',inViewport:inViewport,bounds:{{x:rect.x,y:rect.y,width:rect.width,height:rect.height}},_sel:__sel(el)}};for(var k of Object.keys(item))if(item[k]===undefined)delete item[k];elements.push(item);}}\nreturn JSON.stringify({{elements:elements,total:elements.length,scanTruncated:scanTruncated,title:document.title}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        scope_json = serde_json::to_string(&scope).unwrap_or_else(|_| "\"viewport\"".to_string()),
        role_json = serde_json::to_string(&filter_role).unwrap_or_else(|_| "\"\"".to_string()),
        text_json = serde_json::to_string(&filter_text).unwrap_or_else(|_| "\"\"".to_string()),
    )
}

fn bridge_element_script(input: &Value, op: &str, selector: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "null".to_string());
    let text = input.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".to_string());
    let action_js: String = match op {
        "page.element.click" => "dispatchClick(point);".to_string(),
        "page.element.hover" => "dispatchHover(point);".to_string(),
        "page.element.fill" => format!(
            "if(!editable())return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element does not accept text.'}});if(element.readOnly||!focusTarget())return notInteractable('The element cannot receive text input.');setText({text_json});"
        ),
        "page.element.type_text" => format!(
            "if(!editable())return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element does not accept text.'}});if(element.readOnly||!focusTarget())return notInteractable('The element cannot receive text input.');appendText({text_json});"
        ),
        "page.element.press_key" => {
            let keys = input.get("keys").cloned().unwrap_or(Value::Null);
            let keys_json = match &keys {
                Value::Array(_) => keys.to_string(),
                Value::String(s) => serde_json::to_string(&vec![s.clone()]).unwrap_or_else(|_| "[]".to_string()),
                _ => "[]".to_string(),
            };
            format!(
                "if(!focusTarget())return notInteractable('The element could not receive keyboard focus.');dispatchKeys({keys_json},element);"
            )
        }
        "page.element.select_option" => {
            let value = input.get("value").and_then(Value::as_str).unwrap_or("");
            let label = input.get("label").and_then(Value::as_str).unwrap_or("");
            let index = input.get("index").and_then(Value::as_i64);
            format!(
                "if(!(element instanceof HTMLSelectElement))return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element is not a select.'}});var opts=[].slice.call(element.options);var option=null;if({value_json}!==null&&{value_json}!==undefined)option=opts.find(function(o){{return o.value==={value_json};}});else if({label_json})option=opts.find(function(o){{return o.label==={label_json}||o.text==={label_json};}});else if({index_json}!==null)option=opts[{index_json}];if(!option)return JSON.stringify({{error:'x',code:'ELEMENT_NOT_FOUND',message:'The select option was not found.'}});if(option.disabled||(option.closest('optgroup')&&option.closest('optgroup').disabled))return notInteractable('The select option is disabled.');element.selectedIndex=option.index;element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));if(element.options[element.selectedIndex]!==option)return notInteractable('The page changed the selection back after the option was selected.');",
                value_json = match input.get("value") {
                    Some(Value::String(s)) => serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()),
                    _ => "null".to_string(),
                },
                label_json = serde_json::to_string(label).unwrap_or_else(|_| "\"\"".to_string()),
                index_json = match index {
                    Some(i) => i.to_string(),
                    None => "null".to_string(),
                },
            )
        }
        "page.element.set_checked" => {
            let checked = input.get("checked").and_then(Value::as_bool).unwrap_or(false);
            format!(
                "if(!(element instanceof HTMLInputElement)||(element.type!=='checkbox'&&element.type!=='radio'))return JSON.stringify({{error:'x',code:'UNSUPPORTED_ELEMENT',message:'The element is not checkable.'}});if(element.checked!=={checked}){{dispatchClick(point);if(element.checked!=={checked})return notInteractable('The control did not reach the requested checked state.');}}"
            )
        }
        "page.element.scroll_into_view" => "element.scrollIntoView({block:'center',inline:'center',behavior:'instant'});".to_string(),
        _ => String::new(),
    };
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var element=document.querySelector({sel_json});if(!element||!element.isConnected)return JSON.stringify({{error:'x',code:'STALE_ELEMENT',message:'The element is no longer connected.'}});function belongs(node){{for(var n=node;n;n=n.parentElement||(n.getRootNode()&&n.getRootNode().host))if(n===element)return true;return false;}}function hitAt(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}}function describeOccluder(node){{try{{if(!node||typeof node.tagName!=='string')return null;var parts=[node.tagName.toLowerCase()];var id=node.getAttribute('id');if(id)parts.push('id='+JSON.stringify(id.length>40?id.slice(0,39)+'…':id));var cn=node.getAttribute('class');if(cn&&cn.trim())parts.push('class='+JSON.stringify(cn.trim().split(/\\s+/).slice(0,3).join(' ').slice(0,60)));var role=__sem.roleOf(node);if(role&&role!=='generic')parts.push('role='+JSON.stringify(role.slice(0,30)));var label='<'+parts.join(' ')+'>';var nm=__sem.isSensitive(node)?'':__sem.nameOf(node);return nm?label+' '+JSON.stringify(nm.slice(0,40)):label;}}catch(e){{return null;}}}}\nfunction reachPoint(){{element.scrollIntoView({{block:'center',inline:'center',behavior:'instant'}});var rect=element.getBoundingClientRect();var left=Math.max(0,rect.left),right=Math.min(innerWidth,rect.right),top=Math.max(0,rect.top),bottom=Math.min(innerHeight,rect.bottom);if(right<=left||bottom<=top)return {{point:null,visible:false}};var fractions=[[0.5,0.5],[0.5,0.15],[0.5,0.85],[0.15,0.5],[0.85,0.5],[0.15,0.15],[0.85,0.15],[0.15,0.85],[0.85,0.85]];var occluder=null;for(var i=0;i<fractions.length;i++){{var pt={{x:left+(right-left)*fractions[i][0],y:top+(bottom-top)*fractions[i][1]}};var hit=hitAt(pt.x,pt.y);if(belongs(hit))return {{point:pt,visible:true}};if(!occluder&&hit)occluder=hit;}}return {{point:null,visible:true,occluder:occluder}};}}\nfunction notInteractable(message){{return JSON.stringify({{error:'x',code:'ELEMENT_NOT_INTERACTABLE',message:message}});}}\nfunction focusTarget(){{if(typeof element.focus!=='function')return false;element.focus({{preventScroll:true}});var active=document.activeElement;while(active&&active.shadowRoot&&active.shadowRoot.activeElement)active=active.shadowRoot.activeElement;return active===element;}}\nfunction editable(){{var types=['text','search','url','tel','email','password','number'];return (element instanceof HTMLInputElement&&types.indexOf(element.type)>=0)||element instanceof HTMLTextAreaElement||element.isContentEditable;}}\nfunction setText(v){{if(element.isContentEditable){{element.textContent=v;}}else{{var proto=element instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;var setter=Object.getOwnPropertyDescriptor(proto,'value').set;if(setter)setter.call(element,v);else element.value=v;}}element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));}}\nfunction appendText(v){{if(element.isContentEditable){{document.execCommand('insertText',false,v);}}else{{var proto=element instanceof HTMLTextAreaElement?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;var setter=Object.getOwnPropertyDescriptor(proto,'value').set;var nv=element.value+v;if(setter)setter.call(element,nv);else element.value=nv;}}element.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));element.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));}}\nfunction dispatchKeys(keys,target){{var k=keys[0]||'';var keyName=k.length===1?k:(k==='enter'?'Enter':k==='escape'?'Escape':k==='tab'?'Tab':k==='backspace'?'Backspace':k==='delete'?'Delete':k==='arrowup'?'ArrowUp':k==='arrowdown'?'ArrowDown':k==='arrowleft'?'ArrowLeft':k==='arrowright'?'ArrowRight':k);['keydown','keypress','keyup'].forEach(function(t){{target.dispatchEvent(new KeyboardEvent(t,{{key:keyName,bubbles:true,cancelable:true}}));}});}}\nfunction dispatchClick(point){{var opts={{bubbles:true,cancelable:true,clientX:point.x,clientY:point.y,button:0,buttons:0}};['pointerdown','mousedown','pointerup','mouseup','click'].forEach(function(t){{try{{element.dispatchEvent(new PointerEvent(t,opts));}}catch(e){{element.dispatchEvent(new MouseEvent(t,opts));}}}});try{{element.click();}}catch(e){{}}}}\nfunction dispatchHover(point){{var opts={{bubbles:true,cancelable:true,clientX:point.x,clientY:point.y}};['mouseover','mouseenter','mousemove'].forEach(function(t){{try{{element.dispatchEvent(new PointerEvent(t,opts));}}catch(e){{element.dispatchEvent(new MouseEvent(t,opts));}}}});}}\nif('disabled' in element&&(element.disabled||element.matches(':disabled')))return JSON.stringify({{error:'x',code:'ELEMENT_NOT_INTERACTABLE',message:'The element is disabled.'}});\nvar point=null;\nif({op_json}==='page.element.scroll_into_view'){{element.scrollIntoView({{block:'center',inline:'center',behavior:'instant'}});return JSON.stringify({{ok:true}});}}\nvar reach=reachPoint();\nif(!reach.point){{var covering=reach.visible?describeOccluder(reach.occluder):null;return notInteractable(covering?('The element is covered by '+covering+' at its visible bounds.'):('The element cannot be reached at its visible bounds.'));}}\npoint=reach.point;\n{action_js}\nreturn JSON.stringify({{ok:true,point:point}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        sel_json = sel_json,
        op_json = serde_json::to_string(op).unwrap_or_else(|_| "\"\"".to_string()),
        action_js = action_js,
    )
}

fn bridge_visual_point_script(input: &Value, op: &str, css_x: f64, css_y: f64, target_sel: Option<&str>) -> String {
    let x_json = serde_json::to_string(&css_x).unwrap_or_else(|_| "0".to_string());
    let y_json = serde_json::to_string(&css_y).unwrap_or_else(|_| "0".to_string());
    let guard = match target_sel {
        Some(sel) => {
            let sel_json = serde_json::to_string(sel).unwrap_or_else(|_| "null".to_string());
            format!(
                "var __target=document.querySelector({sel_json});function __belongs(node){{for(var n=node;n;n=n.parentElement||(n.getRootNode()&&n.getRootNode().host))if(n===__target)return true;return false;}}if(!__target||!__belongs(__hit))return JSON.stringify({{error:'guard',code:'ELEMENT_NOT_INTERACTABLE',message:'The detected target changed or became obscured before the click. Observe again.'}});var el=__target;"
            )
        }
        None => "var el=__hit;".to_string(),
    };
    let action = if op == "page.visual.hover" {
        "['mouseover','mouseenter','mousemove'].forEach(function(t){try{el.dispatchEvent(new PointerEvent(t,opts));}catch(e){el.dispatchEvent(new MouseEvent(t,opts));}});"
    } else {
        "['pointerdown','mousedown','pointerup','mouseup','click'].forEach(function(t){try{el.dispatchEvent(new PointerEvent(t,opts));}catch(e){el.dispatchEvent(new MouseEvent(t,opts));}});try{el.click();}catch(e){}"
    };
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __hit=(function(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}})({x_json},{y_json});{guard}var info={{hit:!!el}};if(el){{info.tagName=el.tagName;info.role=__sem.roleOf(el);info.name=__sem.nameOf(el).slice(0,160);var r=el.getBoundingClientRect();info.bounds={{x:r.x,y:r.y,width:r.width,height:r.height}};info.classes=[].slice.call(el.classList||[]).slice(0,12);info.clickable=true;info.disabled=!!el.disabled;var opts={{bubbles:true,cancelable:true,clientX:{x_json},clientY:{y_json},button:0,buttons:0}};{action}}}return JSON.stringify(info);}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        x_json = x_json,
        y_json = y_json,
        guard = guard,
        action = action,
    )
}

fn bridge_ready_script() -> String {
    "(function(){return JSON.stringify({readyState:document.readyState,title:document.title,url:location.href});})()".to_string()
}

fn bridge_drag_script(points: &[(f64, f64)], step_ms: i64) -> String {
    let pts_json = serde_json::to_string(points).unwrap_or_else(|_| "[]".to_string());
    format!(
        "(async function(){{var pts={pts_json};function sleep(ms){{return new Promise(function(r){{setTimeout(r,ms);}});}}function ev(type,x,y,btn){{var t=document.elementFromPoint(x,y)||document;var opts={{bubbles:true,cancelable:true,clientX:x,clientY:y,button:btn||0,buttons:btn?1:0,pointerId:1}};try{{t.dispatchEvent(new PointerEvent(type,opts));}}catch(e){{t.dispatchEvent(new MouseEvent(type,opts));}}}}var first=pts[0];var last=pts[pts.length-1];ev('pointerover',first[0],first[1],0);ev('mouseover',first[0],first[1],0);ev('pointerdown',first[0],first[1],0);ev('mousedown',first[0],first[1],0);for(var i=1;i<pts.length;i++){{ev('pointermove',pts[i][0],pts[i][1],0);ev('mousemove',pts[i][0],pts[i][1],0);if({step_ms}>0)await sleep({step_ms});}}await sleep(100);ev('pointerup',last[0],last[1],0);ev('mouseup',last[0],last[1],0);ev('click',last[0],last[1],0);return JSON.stringify({{ok:true}});}})()",
        pts_json = pts_json,
        step_ms = step_ms,
    )
}

fn bridge_visual_probe_script(input: &Value, css_x: f64, css_y: f64, radius_css: f64, scale_x: f64, scale_y: f64, elements_snapshot_id: &str) -> String {
    let radius = input.get("radius").and_then(Value::as_f64).unwrap_or(48.0);
    format!(
        "(function(){{{sem}\nvar __sem=__semantics({tokens});var __point={{x:{x},y:{y}}};var __radius={radius_css};var __scale={{x:{sx},y:{sy}}};var __snapId={snap_json};\nfunction __sel(el){{var parts=[];var n=el;while(n&&n.nodeType===1){{var tag=n.tagName.toLowerCase();if(n.id){{parts.unshift(tag+'#'+CSS.escape(n.id));break;}}var idx=1;var s=n;while((s=s.previousElementSibling)!=null){{if(s.tagName===n.tagName)idx++;}}parts.unshift(tag+':nth-of-type('+idx+')');n=n.parentElement;}}return parts.join(' > ');}}\nfunction __parent(node){{return node.parentElement||(node.getRootNode()&&node.getRootNode().host);}}\nfunction __disabled(node){{for(var c=node;c;c=__parent(c)){{if(c.matches(':disabled,[inert],[aria-disabled=\"true\"]'))return true;}}return false;}}\nfunction __visible(node){{for(var c=node;c;c=__parent(c)){{var st=getComputedStyle(c);if(st.display==='none'||st.visibility==='hidden'||st.visibility==='collapse'||Number(st.opacity)===0)return false;}}return true;}}\nfunction __evidence(node){{if(!node||/^(CANVAS|IFRAME|EMBED|OBJECT|BODY|HTML)$/.test(node.tagName))return 'none';if(node.matches('button,a[href],input:not([type=\"hidden\"]),select,textarea,summary,[contenteditable=\"true\"],[contenteditable=\"\"]'))return 'native';if(node.matches('[role=\"button\"],[role=\"link\"],[role=\"checkbox\"],[role=\"radio\"],[role=\"switch\"],[role=\"tab\"],[role=\"menuitem\"],[role=\"option\"],[role=\"combobox\"]'))return 'role';if(node.hasAttribute('onclick'))return 'handler';return getComputedStyle(node).cursor==='pointer'?'pointer':'none';}}\nfunction __deepHit(x,y){{var h=document.elementFromPoint(x,y);while(h&&h.shadowRoot){{var inner=h.shadowRoot.elementFromPoint(x,y);if(!inner||inner===h)break;h=inner;}}return h;}}\nfunction __belongs(node,target){{for(var c=node;c;c=__parent(c))if(c===target)return true;return false;}}\nfunction __owner(node){{var pointer=null;for(var c=node;c;c=__parent(c)){{var hint=__evidence(c);if(hint!=='none'&&hint!=='pointer')return c;if(hint==='pointer'&&!pointer)pointer=c;}}return pointer;}}\nvar __hit=__deepHit(__point.x,__point.y);\nvar __target=__hit&&__visible(__hit)&&!__disabled(__hit)&&!/^(CANVAS|IFRAME|EMBED|OBJECT)$/.test(__hit.tagName)?__owner(__hit):null;\nvar candidates=[];var seen=new Set();\nfunction __add(node){{if(seen.has(node)||!__visible(node))return;seen.add(node);var rect=node.getBoundingClientRect();var style=getComputedStyle(node);if(!rect.width||!rect.height||style.display==='none'||style.visibility==='hidden'||style.visibility==='collapse'||Number(style.opacity)===0)return;var dx=Math.max(rect.left-__point.x,0,__point.x-rect.right)*__scale.x;var dy=Math.max(rect.top-__point.y,0,__point.y-rect.bottom)*__scale.y;var distance=Math.hypot(dx,dy);if(distance>__radius)return;var hint=__evidence(node);var isDisabled=__disabled(node);var clickable=hint!=='none'&&!isDisabled;if(clickable&&hint==='pointer'&&__owner(node)!==node)return;if(!clickable&&hint==='none'&&node!==__hit&&node.children.length>0)return;var cx=Math.max(0,Math.min(innerWidth-1,(rect.left+rect.right)/2));var cy=Math.max(0,Math.min(innerHeight-1,(rect.top+rect.bottom)/2));if(node!==__target&&!__belongs(__deepHit(cx,cy),node))return;var role=(node.getAttribute('role')||(node.tagName==='BUTTON'?'button':node.tagName==='A'?'link':'generic')).slice(0,80);var name=node.getAttribute('aria-label')||node.getAttribute('title')||node.getAttribute('alt')||node.getAttribute('placeholder')||(/^(INPUT|TEXTAREA|SELECT)$/.test(node.tagName)?'':node.textContent||'');candidates.push({{node:node,distance:distance,data:{{tagName:node.tagName.toLowerCase(),role:role,name:name.slice(0,1024).replace(/\\s+/g,' ').trim().slice(0,160),...(node.id?{{id:node.id.slice(0,128)}}:{{}}),classes:[].slice.call(node.classList||[]).slice(0,12).map(function(v){{return v.slice(0,128);}}),clickable:clickable,disabled:isDisabled,evidence:hint,bounds:{{x:rect.x*__scale.x,y:rect.y*__scale.y,width:rect.width*__scale.x,height:rect.height*__scale.y}},_sel:__sel(node)}}}});}}\nif(__target)__add(__target);if(__hit)__add(__hit);var scanned=0;var truncated=false;function __visit(root){{var nodes=root.querySelectorAll('*');for(var i=0;i<nodes.length;i++){{if(++scanned>10000){{truncated=true;return;}}__add(nodes[i]);if(nodes[i].shadowRoot)__visit(nodes[i].shadowRoot);if(truncated)return;}}}}if(!candidates.some(function(it){{return it.node===__target;}}))__visit(document);\ncandidates.sort(function(a,b){{return Number(b.node===__target)-Number(a.node===__target)||Number(b.data.clickable)-Number(a.data.clickable)||a.distance-b.distance;}});\nif(candidates.length>24)truncated=true;\nvar selected=candidates.slice(0,24);\nselected.forEach(function(item,index){{if(item.data.clickable)item.data.ref='e'+(index+1);}});\nvar targetInfo=null;for(var i=0;i<selected.length;i++)if(selected[i].node===__target)targetInfo=selected[i].data;\nvar nearby=targetInfo?[]:selected.map(function(it){{return it.data;}});\nreturn JSON.stringify({{outcome:'no_target',...(targetInfo?{{target:targetInfo}}:{{}}),nearby:nearby,elementsSnapshotId:__snapId,radius:__radius,coordinateSpace:'image',truncated:truncated,needsVisualConfirmation:!targetInfo&&!nearby.some(function(it){{return it.clickable;}}),message:''}});}})()",
        sem = BRIDGE_SEMANTICS_JS,
        tokens = BRIDGE_SENSITIVE_TOKENS_JSON,
        x = css_x,
        y = css_y,
        radius_css = radius_css,
        sx = scale_x,
        sy = scale_y,
        snap_json = serde_json::to_string(elements_snapshot_id).unwrap_or_else(|_| "\"\"".to_string()),
    )
}

fn bridge_find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
