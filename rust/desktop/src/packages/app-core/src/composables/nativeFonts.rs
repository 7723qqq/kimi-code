use super::useLocalFonts::{LocalFontFace, LocalFontsRuntime};
use fontdb::{Database, ID};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

pub static BUNDLED_FONTS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/native-fonts.rs"));
pub static BUNDLED_LICENSES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/native-font-licenses.rs"));
const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;

struct NativeFonts {
    database: Database,
    faces: HashMap<String, (ID, String)>,
    bytes: VecDeque<(String, Arc<Vec<u8>>)>,
}

fn database() -> &'static Mutex<Option<NativeFonts>> {
    static DATABASE: OnceLock<Mutex<Option<NativeFonts>>> = OnceLock::new();
    DATABASE.get_or_init(Default::default)
}

pub fn font_bytes(family: &str) -> Result<(String, Arc<Vec<u8>>), String> {
    let mut fonts = database().lock().unwrap_or_else(|error| error.into_inner());
    let fonts = fonts.as_mut().ok_or("Native fonts are still loading")?;
    let (id, name) = fonts.faces.get(family).cloned().ok_or_else(|| format!("Font family is unavailable: {family}"))?;
    if let Some(index) = fonts.bytes.iter().position(|(key, _)| key == family) {
        let value = fonts.bytes.remove(index).ok_or("Font cache entry disappeared")?;
        let bytes = value.1.clone();
        fonts.bytes.push_back(value);
        return Ok((name, bytes));
    }
    let bytes = fonts.database.with_face_data(id, |data, _| {
        if data.len() > MAX_FONT_BYTES { Err("Native font exceeds the metadata read limit".to_string()) }
        else { Ok(Arc::new(data.to_vec())) }
    }).ok_or("Native font data could not be read")??;
    while fonts.bytes.len() >= 8 || fonts.bytes.iter().map(|(_, bytes)| bytes.len()).sum::<usize>().saturating_add(bytes.len()) > MAX_FONT_BYTES {
        if fonts.bytes.pop_front().is_none() { break; }
    }
    fonts.bytes.push_back((family.to_string(), bytes.clone()));
    Ok((name, bytes))
}

struct NativeLocalFontsRuntime;
impl LocalFontsRuntime for NativeLocalFontsRuntime {
    fn has_query_local_fonts(&self) -> bool { true }
    fn has_permissions_query(&self) -> bool { false }
    fn query_permission_state(&mut self, _: &str) -> Result<String, ()> { Err(()) }
    fn query_local_fonts(&mut self) -> Result<Vec<LocalFontFace>, ()> {
        let fonts = database().lock().unwrap_or_else(|error| error.into_inner());
        let fonts = fonts.as_ref().ok_or(())?;
        Ok(fonts.faces.iter().map(|(family, (_, postscript))| LocalFontFace {
            family: serde_json::json!(family), style: serde_json::json!("Regular"), fullName: serde_json::json!(postscript),
            postscriptName: postscript.clone(), blob: serde_json::json!({"nativeFont": family}),
        }).collect())
    }
}

pub fn initialize(text_system: &gpui_kit::TextSystem) -> Result<(), String> {
    use std::borrow::Cow;
    text_system.add_fonts(BUNDLED_FONTS.iter().map(|(_, bytes)| Cow::Borrowed(*bytes)).collect())
        .map_err(|error| format!("Install bundled fonts: {error}"))?;
    let mut db = Database::new();
    db.load_system_fonts();
    for (_, bytes) in BUNDLED_FONTS { db.load_font_data(bytes.to_vec()); }
    let mut faces: HashMap<String, (ID, String, u16)> = HashMap::new();
    for face in db.faces() {
        let score = face.weight.0.abs_diff(400).saturating_add(if face.style == fontdb::Style::Normal { 0 } else { 1000 });
        for (family, _) in &face.families {
            if faces.get(family).is_none_or(|(_, _, previous)| score < *previous) {
                faces.insert(family.clone(), (face.id, face.post_script_name.clone(), score));
            }
        }
    }
    *database().lock().unwrap_or_else(|error| error.into_inner()) = Some(NativeFonts {
        database: db, faces: faces.into_iter().map(|(family, (id, name, _))| (family, (id, name))).collect(), bytes: VecDeque::new(),
    });
    super::useLocalFonts::set_local_fonts_runtime(Some(Box::new(NativeLocalFontsRuntime)));
    super::useLocalFonts::query_local_fonts();
    Ok(())
}
