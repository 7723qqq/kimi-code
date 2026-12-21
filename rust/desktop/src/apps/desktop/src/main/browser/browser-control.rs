//! Ported from apps/desktop/src/main/browser/browser-control.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;










pub const BRIDGE_SEMANTICS_JS: &str = r#"function __semantics(tokens){function isSensitive(el){var ac=(el.getAttribute('autocomplete')||'').trim().toLowerCase().split(/\s+/);if(ac.some(function(t){return tokens.indexOf(t)>=0;}))return true;return el.tagName==='INPUT'&&(el.getAttribute('type')||'text').trim().toLowerCase()==='password';}function textOf(el){return ((el.innerText||el.textContent||'').replace(/\s+/g,' ').trim());}function roleOf(el){var ex=el.getAttribute('role');if(ex)return ex;var tag=el.tagName.toLowerCase();if(tag==='a')return 'link';if(tag==='button')return 'button';if(tag==='select')return 'combobox';if(tag==='textarea')return 'textbox';if(/^h[1-6]$/.test(tag))return 'heading';if(tag==='input'){var ty=(el.getAttribute('type')||'text').toLowerCase();if(ty==='checkbox'||ty==='radio')return ty;if(ty==='button'||ty==='submit'||ty==='reset')return 'button';if(ty==='range')return 'slider';if(ty==='search')return el.list?'combobox':'searchbox';if(ty==='number')return 'spinbutton';return 'textbox';}return el.isContentEditable?'textbox':'generic';}function nameOf(el){var lb=el.getAttribute('aria-labelledby');if(lb){var lab=lb.split(/\s+/).map(function(id){var n=document.getElementById(id);return n?n.textContent||'':'';}).join(' ').replace(/\s+/g,' ').trim();if(lab)return lab;}var direct=el.getAttribute('aria-label')||el.getAttribute('alt')||el.getAttribute('title');if(direct)return direct.trim();var labels=el.labels;if(labels&&labels.length){var lt=[].slice.call(labels).map(textOf).join(' ').trim();if(lt)return lt;}return (el.getAttribute('placeholder')||(isSensitive(el)?'':textOf(el))).trim();}return {isSensitive:isSensitive,textOf:textOf,roleOf:roleOf,nameOf:nameOf};}"#;

pub const BRIDGE_SENSITIVE_TOKENS_JSON: &str = r#"["current-password","new-password","one-time-code","cc-number","cc-csc"]"#;

pub const BRIDGE_COLLECT_TEXT_JS: &str = r#"function __collectText(scope){
var root=scope.selector?document.querySelector(scope.selector):document.body;
if(!root||!root.isConnected)throw new Error((scope.kind==='element'?'STALE_ELEMENT':'PAGE_NOT_READY')+': text scope is no longer available.');
var tokens=["current-password","new-password","one-time-code","cc-number","cc-csc"];
var groups=[];var scanned=0;var characters=0;var scanTruncated=false;
function parentOf(node){return node.assignedSlot||node.parentElement||((node.getRootNode()||{}).host||null);}
function ownerOf(node){var fallback=null;for(var parent=parentOf(node);parent;parent=parentOf(parent)){var tag=parent.tagName.toLowerCase();if(tag==='tr')return {element:parent,kind:'table-row'};if(tag==='li')return {element:parent,kind:'list-item'};if(/^h[1-6]$/.test(tag))return {element:parent,kind:'heading'};if(!fallback&&/^(p|pre|blockquote|div|section|article)$/.test(tag))fallback=parent;if(parent===root)break;}return {element:fallback||root,kind:'paragraph'};}
var stack=[root];
while(stack.length){
if(++scanned>10000||characters>=256000){scanTruncated=true;break;}
var node=stack.pop();
if(node.nodeType===1){
var element=node;
if(/^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|INPUT|TEXTAREA|SELECT)$/.test(element.tagName))continue;
var autocomplete=(element.getAttribute('autocomplete')||'').toLowerCase().split(/\s+/);
if(autocomplete.some(function(t){return tokens.indexOf(t)>=0;}))continue;
var style=getComputedStyle(element);
if(style.display==='none'||style.visibility==='hidden'||style.visibility==='collapse'||Number(style.opacity)===0)continue;
var children=element.tagName==='SLOT'?(element.assignedNodes({flatten:true})):(element.shadowRoot?element.shadowRoot.childNodes:element.childNodes);
for(var i=children.length-1;i>=0;i--)stack.push(children[i]);
}else if(node.nodeType===3&&node.nodeValue){
var parent=parentOf(node);if(!parent)continue;
var range=document.createRange();range.selectNodeContents(node);
if(range.getClientRects().length===0)continue;
var rect=range.getBoundingClientRect();
if(scope.kind==='viewport'){if(rect.bottom<=0||rect.right<=0||rect.top>=innerHeight||rect.left>=innerWidth)continue;}
var owner=ownerOf(node);
var group=groups[groups.length-1];
if(!group||group.element!==owner.element){group={element:owner.element,kind:owner.kind,pieces:[],lastRect:null};groups.push(group);}
var remaining=256000-characters;
var value=node.nodeValue.slice(0,remaining);
var previous=group.lastRect;
if(previous&&(rect.top>=previous.bottom-0.5||rect.left>previous.right+1))group.pieces.push(' ');
group.pieces.push(value);group.lastRect=rect;characters+=value.length;
if(value.length<node.nodeValue.length){scanTruncated=true;break;}
}}
var blocks=[];var index=0;
for(var gi=0;gi<groups.length;gi++){
var g=groups[gi];var text=g.pieces.join('').replace(/\s+/g,' ').trim();if(!text)continue;
var id='b'+(++index);var offset=0;var part=0;
while(offset<text.length){
if(blocks.length>=2000){scanTruncated=true;break;}
var end=Math.min(offset+512,text.length);
if(end<text.length&&/[\uD800-\uDBFF]/.test(text[end-1]))end--;
blocks.push({id:id,kind:g.kind,text:text.slice(offset,end),part:++part,continued:end<text.length});
offset=end;
}
if(blocks.length>=2000){scanTruncated=scanTruncated||index<groups.length||offset<text.length;break;}
}
return {blocks:blocks,scanTruncated:scanTruncated};
}"#;

