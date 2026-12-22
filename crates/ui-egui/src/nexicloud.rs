//! ☁ Salva su NexiCloud: salva il documento corrente come `.docx` cifrato nel
//! NexiDrive esistente, con lo stesso protocollo del sito e dell'app Drive
//! (indice fissato nel canale Telegram, account Nexiquar, file `nexqenc-v1`).
//!
//! La password Nexiquar è chiesta nella pagina File › Salva su NexiCloud, è
//! mascherata, non viene salvata da nessuna parte e vive solo nella memoria
//! del thread/task che fa l'upload. Il lavoro di rete non blocca la UI:
//! nativo su un thread, web con `fetch` asincrono. I file sono caricati con
//! `maxPrivacy` (nessuna chiave company), che il Drive scarica e decifra con
//! la sola chiave utente, come i file max-privacy caricati dal sito.

use std::sync::mpsc::{Receiver, channel};

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _, clicked};
use craft::ui::display::Text;
use craft::ui::form::{Field, FieldGroup};
use craft::ui::notices::Notice;
use craft::ui::runtime::env::Label;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::nexicloud_config as config;

/// Limite upload del Drive (50 MB di file in chiaro).
const MAX_UPLOAD: usize = 50 * 1024 * 1024;
/// Limite download del Drive (indice incluso).
const MAX_DOWNLOAD: usize = 20 * 1024 * 1024;
const KDF_ITERATIONS: u32 = 310_000;
const ENC_FORMAT: &str = "nexqenc-v1";
const KEY_VERIFIER_MESSAGE: &str = "nexiquar-user-key-verifier-v1";
const LEGACY_OWNER: &str = "nn lo so";
const MAGIC: &[u8; 8] = b"NEXQENC1";

/// Stato della pagina File › Salva su NexiCloud, per finestra. La password
/// sta qui solo mentre la si scrive: all'avvio del salvataggio viene presa
/// (il campo si svuota) e passa al thread/task di rete.
#[derive(Default)]
pub(crate) struct State {
    username: String,
    password: String,
    busy: bool,
    /// Ultimo esito da mostrare nella pagina: `(riuscito, messaggio)`.
    status: Option<(bool, String)>,
    rx: Option<Receiver<Result<String, String>>>,
}

impl State {
    fn take_result(&mut self) -> Option<Result<String, String>> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(result) => {
                self.rx = None;
                self.busy = false;
                Some(result)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                Some(Err("Salvataggio su NexiCloud interrotto, riprova.".into()))
            }
        }
    }
}

/// Raccoglie l'esito di un salvataggio finito: lo mostra nella pagina e
/// nella barra di stato, anche se l'utente è tornato al documento.
pub(crate) fn poll(app: &mut WordApp) {
    if let Some(result) = app.backstage_state.nexicloud.take_result() {
        let (ok, message) = match result {
            Ok(message) => (true, message),
            Err(message) => (false, message),
        };
        app.backstage_state.nexicloud.status = Some((ok, message.clone()));
        app.status(message);
    }
}

/// Il nome con cui il documento viene salvato su NexiCloud: il suo nome
/// corrente (o il titolo), sempre con estensione `.docx`.
pub(crate) fn document_name(app: &WordApp) -> String {
    let mut stem = app.title_stem();
    for ext in [".docx", ".docm", ".dotx", ".dotm", ".doc", ".odt", ".txt", ".md", ".rtf", ".html"] {
        if stem.to_ascii_lowercase().ends_with(ext) {
            stem.truncate(stem.len() - ext.len());
            break;
        }
    }
    let stem: String = stem.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let stem = stem.trim().trim_matches('.').trim();
    if stem.is_empty() { "Documento.docx".into() } else { format!("{stem}.docx") }
}

/// La pagina File › ☁ Salva su NexiCloud: nome del documento, credenziali
/// Nexiquar (password mascherata, mai salvata), pulsante ed esito.
pub(crate) fn page(ui: &mut egui::Ui, app: &mut WordApp) {
    let _ = Text::new(Label::from("☁ Salva su NexiCloud".to_owned())).role(TypeRole::Display).show(ui);
    let name = document_name(app);
    let _ = Text::new(Label::from(format!(
        "Salva «{name}» cifrato nel tuo NexiDrive, nella cartella principale. La password Nexiquar non viene salvata."
    )))
    .show(ui);
    let state = &mut app.backstage_state.nexicloud;
    let _ = FieldGroup::new(Label::from("Account Nexiquar".to_owned())).show(ui, |ui, _| {
        let _ = Field::new(Label::from("ID utente Nexiquar".to_owned())).show(ui, |ui, _| {
            let _ =
                TextField::new(Label::from("ID utente Nexiquar".to_owned()), Bind::bound(&mut state.username)).id_salt("nexicloud-username").show(ui);
        });
        let _ = Field::new(Label::from("Password Nexiquar".to_owned())).show(ui, |ui, _| {
            let _ = TextField::new(Label::from("Password Nexiquar".to_owned()), Bind::bound(&mut state.password))
                .id_salt("nexicloud-password")
                .masked()
                .show(ui);
        });
    });
    let busy = app.backstage_state.nexicloud.busy;
    let ready = !busy
        && app.has_document()
        && !app.backstage_state.nexicloud.username.trim().is_empty()
        && !app.backstage_state.nexicloud.password.is_empty();
    if clicked(&Button::new(Label::from("☁ Salva su NexiCloud".to_owned())).id_salt("nexicloud-save").enabled(ready).show(ui)) {
        start(ui.ctx().clone(), app);
    }
    if app.backstage_state.nexicloud.busy {
        let _ = Text::new(Label::from("Salvataggio su NexiCloud in corso…".to_owned())).show(ui);
    }
    if let Some((ok, message)) = app.backstage_state.nexicloud.status.clone() {
        let _ = Notice::new(if ok { Tone::Good } else { Tone::Bad }, message).show(ui);
    }
}

/// Serializza il documento corrente in `.docx` e avvia l'upload fuori dalla
/// UI (thread nativo, task `fetch` sul web).
fn start(ctx: egui::Context, app: &mut WordApp) {
    if app.backstage_state.nexicloud.busy {
        return;
    }
    let username = app.backstage_state.nexicloud.username.trim().to_owned();
    // La password lascia subito il campo: vive solo nel thread/task di rete.
    let password = std::mem::take(&mut app.backstage_state.nexicloud.password);
    if username.is_empty() || password.is_empty() {
        app.backstage_state.nexicloud.status = Some((false, "Inserisci ID utente e password Nexiquar.".into()));
        return;
    }
    // Il testo scritto in Markdown Source entra nel documento prima, come per
    // il salvataggio normale.
    wordcraft_engine::cmd::md_source::apply(&mut app.session);
    let name = document_name(app);
    let doc_password = app.session.password.as_ref().map(wordcraft_engine::Password::as_str);
    let bytes = match wordcraft_engine::io::save_bytes_with(&name, &app.session.doc, doc_password, &Default::default()) {
        Ok(bytes) => bytes,
        Err(error) => {
            app.backstage_state.nexicloud.status = Some((false, format!("Non riesco a preparare il .docx: {error}")));
            return;
        }
    };
    if bytes.len() > MAX_UPLOAD {
        app.backstage_state.nexicloud.status = Some((false, format!("{name} supera i 50 MB, il massimo per NexiCloud.")));
        return;
    }
    let (tx, rx) = channel();
    app.backstage_state.nexicloud.rx = Some(rx);
    app.backstage_state.nexicloud.busy = true;
    app.backstage_state.nexicloud.status = None;
    spawn_save(ctx, tx, username, password, name, bytes);
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_save(
    ctx: egui::Context,
    tx: std::sync::mpsc::Sender<Result<String, String>>,
    username: String,
    password: String,
    name: String,
    bytes: Vec<u8>,
) {
    std::thread::spawn(move || {
        let mut transport = NativeTransport::new();
        let result = save_with_transport(&mut transport, &username, &password, &name, &bytes);
        let _ = tx.send(result);
        ctx.request_repaint();
    });
}

#[cfg(target_arch = "wasm32")]
fn spawn_save(
    ctx: egui::Context,
    tx: std::sync::mpsc::Sender<Result<String, String>>,
    username: String,
    password: String,
    name: String,
    bytes: Vec<u8>,
) {
    wasm_bindgen_futures::spawn_local(async move {
        let result = save_web(&username, &password, &name, &bytes).await;
        let _ = tx.send(result);
        ctx.request_repaint();
    });
}

// ---------- crypto (identica a Crypto.java / drive.html) ----------

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| "Generatore casuale non disponibile".to_string())?;
    Ok(bytes)
}

fn sha256_hex(text: &str) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// PBKDF2-HMAC-SHA256 con materiale `password + "\0" + userId` (byte UTF-8),
/// come WebCrypto nel sito e `Crypto.deriveRawKey` nell'app Drive.
fn derive_raw_key(password: &str, user_id: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    let material = format!("{password}\0{user_id}");
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(material.as_bytes(), salt, iterations, &mut key);
    key
}

fn verifier(raw_key: &[u8]) -> String {
    use sha2::Digest as _;
    // HMAC-SHA256 (chiave di 32 byte, blocco di 64).
    let mut key_block = [0u8; 64];
    if raw_key.len() > 64 {
        key_block[..32].copy_from_slice(&sha2::Sha256::digest(raw_key));
    } else {
        key_block[..raw_key.len()].copy_from_slice(raw_key);
    }
    let inner: Vec<u8> = key_block.iter().map(|b| b ^ 0x36).chain(KEY_VERIFIER_MESSAGE.bytes()).collect();
    let outer: Vec<u8> = key_block.iter().map(|b| b ^ 0x5c).chain(sha2::Sha256::digest(&inner)).collect();
    B64.encode(sha2::Sha256::digest(&outer))
}

fn aes_gcm_encrypt(key: &[u8], iv: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    use aes_gcm::aead::{Aead as _, KeyInit as _};
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).map_err(|_| "Chiave di cifratura non valida".to_string())?;
    let nonce = aes_gcm::Nonce::try_from(iv).map_err(|_| "Chiave di cifratura non valida".to_string())?;
    cipher.encrypt(&nonce, plain).map_err(|_| "Cifratura non riuscita".to_string())
}

fn aes_gcm_decrypt(key: &[u8], iv: &[u8], cipher_text: &[u8]) -> Result<Vec<u8>, String> {
    use aes_gcm::aead::{Aead as _, KeyInit as _};
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).map_err(|_| "Chiave di cifratura non valida".to_string())?;
    let nonce = aes_gcm::Nonce::try_from(iv).map_err(|_| "Chiave di cifratura non valida".to_string())?;
    cipher.decrypt(&nonce, cipher_text).map_err(|_| "Password Nexiquar non corretta".to_string())
}

fn unb64(text: Option<&str>) -> Vec<u8> {
    text.and_then(|t| B64.decode(t).ok()).unwrap_or_default()
}

/// Formato `nexqenc-v1` identico al sito, con `maxPrivacy`: la chiave del
/// file è wrappata solo per l'utente (`companyWrappedKey: null`), quindi il
/// Drive la decifra con la sola chiave utente, senza RSA.
fn encrypt_nexqenc(plain: &[u8], master_raw: &[u8]) -> Result<Vec<u8>, String> {
    let file_key = random_bytes::<32>()?;
    let nonce = random_bytes::<12>()?;
    let user_iv = random_bytes::<12>()?;
    let encrypted = aes_gcm_encrypt(&file_key, &nonce, plain)?;
    let user_wrapped = aes_gcm_encrypt(master_raw, &user_iv, &file_key)?;
    let header = json!({
        "v": 1,
        "format": ENC_FORMAT,
        "nonce": B64.encode(nonce),
        "userIv": B64.encode(user_iv),
        "userWrappedKey": B64.encode(user_wrapped),
        "companyWrappedKey": Value::Null,
    });
    let header_bytes = serde_json::to_vec(&header).map_err(|_| "Cifratura non riuscita".to_string())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 4 + header_bytes.len() + encrypted.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header_bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(&encrypted);
    Ok(out)
}

/// Decifra `nexqenc-v1` come `Crypto.decryptNexqenc`: serve ai test per
/// provare che un file caricato da qui si riapre con la chiave utente.
#[cfg(test)]
fn decrypt_nexqenc(bytes: &[u8], master_raw: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err("File cifrato non valido".into());
    }
    let header_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let start = 12 + header_len;
    if start > bytes.len() {
        return Err("Header cifrato non valido".into());
    }
    let header: Value = serde_json::from_slice(&bytes[12..start]).map_err(|_| "Header cifrato non valido".to_string())?;
    let file_key =
        aes_gcm_decrypt(master_raw, &unb64(str_of(header.get("userIv")).as_deref()), &unb64(str_of(header.get("userWrappedKey")).as_deref()))?;
    aes_gcm_decrypt(&file_key, &unb64(str_of(header.get("nonce")).as_deref()), &bytes[start..])
}

fn crea_crypto_meta(password: &str, user_id: &str) -> Result<Value, String> {
    let salt = random_bytes::<16>()?;
    let raw = derive_raw_key(password, user_id, &salt, KDF_ITERATIONS);
    Ok(json!({
        "v": 1,
        "userSalt": B64.encode(salt),
        "verifier": verifier(&raw),
        "kdf": {"name": "PBKDF2", "hash": "SHA-256", "iterations": KDF_ITERATIONS},
        "companyPublicKey": config::COMPANY_PUBLIC_KEY_SPKI,
    }))
}

// ---------- JSON helpers (semantica di Json.java) ----------

fn obj_of(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

fn arr_of(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

fn str_of(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

fn str_or(value: Option<&Value>, default: &str) -> String {
    str_of(value).unwrap_or_else(|| default.to_owned())
}

fn bool_of(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
}

fn lng_of(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number.as_i64().or_else(|| number.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

fn now_ms() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        if ms.is_finite() && ms > 0.0 { ms as u64 } else { 0 }
    }
}

fn now_iso() -> String {
    wordcraft_engine::cmd::now_iso()
}

fn base36(mut value: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn nid() -> String {
    let random = random_bytes::<4>().map(u32::from_be_bytes).unwrap_or(0) as u64 % 2_176_782_336;
    format!("i{}{}", base36(now_ms()), base36(random))
}

fn normalizza_user_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("nexiquar@gmail.com") { LEGACY_OWNER.to_owned() } else { trimmed.to_owned() }
}

// ---------- indice (normalizeIndex / normalizeItem / syncCompat) ----------

fn normalize_item(item: &Map<String, Value>) -> Value {
    let mut out = item.clone();
    let folder = str_of(item.get("tipo")).as_deref() == Some("cartella")
        || (item.get("file").is_none_or(Value::is_null)
            && item.get("fileId").is_none_or(Value::is_null)
            && item.get("messageId").is_none_or(Value::is_null));
    let genitore = item.get("genitore").or_else(|| item.get("parentId")).or_else(|| item.get("folderId"));
    let originale = item.get("genitore_originale").or_else(|| item.get("originalParentId")).or_else(|| item.get("originalFolderId"));
    let parent = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(text)) if text == "root" => Value::Null,
        Some(other) => json!(str_or(Some(other), "")),
    };
    out.insert("id".into(), json!(str_of(item.get("id")).unwrap_or_else(nid)));
    out.insert("tipo".into(), json!(if folder { "cartella" } else { "file" }));
    out.insert("nome".into(), json!(str_of(item.get("nome")).unwrap_or_else(|| str_or(item.get("name"), if folder { "Cartella" } else { "file" }))));
    out.insert("genitore".into(), parent(genitore));
    out.insert("owner".into(), json!(str_or(item.get("owner"), LEGACY_OWNER)));
    out.insert("preferito".into(), json!(bool_of(item.get("preferito")) || bool_of(item.get("starred"))));
    let trashed = if item.contains_key("cestinato") { bool_of(item.get("cestinato")) } else { bool_of(item.get("trashed")) };
    out.insert("cestinato".into(), json!(trashed));
    out.insert(
        "cestinato_il".into(),
        item.get("cestinato_il").filter(|v| !v.is_null()).or_else(|| item.get("trashedAt")).cloned().unwrap_or(Value::Null),
    );
    out.insert("genitore_originale".into(), parent(originale));
    let creato =
        str_of(item.get("creato_il")).or_else(|| str_of(item.get("createdAt"))).or_else(|| str_of(item.get("upload_at"))).unwrap_or_else(now_iso);
    out.insert("creato_il".into(), json!(creato));
    out.insert("upload_at".into(), json!(str_of(item.get("upload_at")).or_else(|| str_of(item.get("createdAt"))).unwrap_or_else(|| creato.clone())));
    if !folder {
        let file = item.get("file").filter(|v| !v.is_null()).or_else(|| item.get("fileId")).cloned().unwrap_or(Value::Null);
        out.insert("file".into(), file.clone());
        out.insert("fileId".into(), file);
        out.insert("messageId".into(), item.get("messageId").cloned().unwrap_or(Value::Null));
        out.insert("size".into(), json!(lng_of(item.get("size"))));
        out.insert("mime".into(), json!(str_or(item.get("mime"), "application/octet-stream")));
        let encrypted = if item.contains_key("encrypted") { bool_of(item.get("encrypted")) } else { bool_of(item.get("enc")) };
        out.insert("encrypted".into(), json!(encrypted));
        out.insert("enc".into(), json!(encrypted));
        out.insert("encFormat".into(), json!(str_or(item.get("encFormat"), ENC_FORMAT)));
        out.insert("maxPrivacy".into(), json!(bool_of(item.get("maxPrivacy"))));
        let encrypted_size = lng_of(item.get("encryptedSize"));
        out.insert("encryptedSize".into(), json!(if encrypted_size > 0 { encrypted_size } else { lng_of(item.get("size")) }));
    }
    Value::Object(out)
}

fn normalize_index(raw: &Value) -> Value {
    let mut out = obj_of(Some(raw));
    let mut items = Vec::new();
    if matches!(raw.get("items"), Some(Value::Array(_))) {
        for item in arr_of(raw.get("items")) {
            if !item.is_null() {
                items.push(normalize_item(&obj_of(Some(&item))));
            }
        }
    } else {
        for (key, tipo) in [("folders", "cartella"), ("files", "file")] {
            for entry in arr_of(raw.get(key)) {
                let mut map = obj_of(Some(&entry));
                map.insert("tipo".into(), json!(tipo));
                items.push(normalize_item(&map));
            }
        }
    }
    out.insert("items".into(), Value::Array(items));
    if !matches!(out.get("accounts"), Some(Value::Array(_))) {
        out.insert("accounts".into(), json!([]));
    }
    Value::Object(out)
}

/// Mantiene la compatibilità `folders`/`files`/`items` come il sito.
fn sync_compat(index: &mut Value) {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    let mut items = Vec::new();
    for entry in arr_of(index.get("items")) {
        if entry.is_null() {
            continue;
        }
        let item = normalize_item(&obj_of(Some(&entry)));
        let get = |key: &str| item.get(key).cloned().unwrap_or(Value::Null);
        if str_of(item.get("tipo")).as_deref() == Some("cartella") {
            folders.push(json!({
                "id": get("id"), "name": get("nome"), "owner": get("owner"),
                "parentId": if get("genitore").is_null() { json!("root") } else { get("genitore") },
                "createdAt": get("creato_il"),
                "trashed": get("cestinato"), "trashedAt": get("cestinato_il"),
                "originalParentId": get("genitore_originale"),
                "starred": get("preferito"),
            }));
        } else {
            files.push(json!({
                "id": get("id"), "name": get("nome"), "owner": get("owner"),
                "size": get("size"), "mime": get("mime"),
                "fileId": get("file"), "messageId": get("messageId"),
                "folderId": if get("genitore").is_null() { json!("root") } else { get("genitore") },
                "createdAt": get("upload_at"),
                "trashed": get("cestinato"), "trashedAt": get("cestinato_il"),
                "originalFolderId": get("genitore_originale"),
                "starred": get("preferito"),
                "enc": get("encrypted") != json!(false),
                "encFormat": get("encFormat"),
                "maxPrivacy": get("maxPrivacy"),
                "encryptedSize": get("encryptedSize"),
            }));
        }
        items.push(item);
    }
    if let Value::Object(map) = index {
        map.insert("items".into(), Value::Array(items));
        map.insert("app".into(), json!("Nexiquar Cloud Drive"));
        map.insert("version".into(), json!(2));
        map.insert("updatedAt".into(), json!(now_iso()));
        map.insert("folders".into(), Value::Array(folders));
        map.insert("files".into(), Value::Array(files));
        map.remove("_telegram");
    }
}

/// Aggiunge `item` all'indice appena riletto, senza perdere account o item
/// di altri: se l'id c'è già (retry), non lo duplica.
fn merge_item(index: &mut Value, item: Value) {
    let normalized = normalize_item(&obj_of(Some(&item)));
    let id = str_of(normalized.get("id"));
    let mut items = arr_of(index.get("items"));
    if !items.iter().any(|existing| str_of(existing.get("id")) == id) {
        items.push(normalized);
    }
    if let Value::Object(map) = index {
        map.insert("items".into(), Value::Array(items));
    }
}

// ---------- account (login di DriveClient, senza creare account nuovi) ----------

struct Auth {
    username: String,
    master: Vec<u8>,
    /// L'indice va riscritto prima dell'upload (meta di cifratura creati ora).
    index_dirty: bool,
}

fn iterations_of(meta: &Map<String, Value>) -> u32 {
    let iterations = lng_of(obj_of(meta.get("kdf")).get("iterations"));
    if iterations > 0 { iterations as u32 } else { KDF_ITERATIONS }
}

fn prepara_chiave(meta: &Map<String, Value>, password: &str, user_id: &str, candidates: &[Option<String>]) -> Result<Vec<u8>, String> {
    let iterations = iterations_of(meta);
    let salt = unb64(str_of(meta.get("userSalt")).as_deref());
    let expected = str_of(meta.get("verifier")).unwrap_or_default();
    let mut ids = vec![user_id.to_owned()];
    for id in [LEGACY_OWNER, "nexiquar@gmail.com", "Nexiquar", "nexiquar", "admin", "Administrator"] {
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_owned());
        }
    }
    for candidate in candidates.iter().flatten() {
        if !ids.contains(candidate) {
            ids.push(candidate.clone());
        }
    }
    for id in &ids {
        let raw = derive_raw_key(password, id, &salt, iterations);
        if constant_time_eq(&verifier(&raw), &expected) {
            return Ok(raw.to_vec());
        }
    }
    Err("ID utente o password non corretti per questo cloud".into())
}

/// Verifica account e password nell'indice e ricava la chiave master, come
/// `DriveClient.login`: `wrappedMasterKey` se c'è, altrimenti i meta crypto
/// dell'account o dell'indice (creandoli, e segnando l'indice da riscrivere,
/// se mancano del tutto). Non crea account nuovi: da NexiWord si salva con
/// un account Nexiquar che esiste già.
fn authenticate(index: &mut Value, raw_input: &str, password: &str) -> Result<Auth, String> {
    let raw = raw_input.trim();
    if raw.is_empty() || password.is_empty() {
        return Err("Inserisci ID utente e password Nexiquar".into());
    }
    let user_id = normalizza_user_id(raw);
    let raw_lower = raw.to_ascii_lowercase();
    let mut accounts = arr_of(index.get("accounts"));
    let position = accounts.iter().position(|account| {
        str_of(account.get("username")).as_deref() == Some(user_id.as_str())
            || str_of(account.get("username")).as_deref() == Some(raw_lower.as_str())
            || str_of(account.get("email")).is_some_and(|email| email.to_ascii_lowercase() == raw_lower)
    });
    let Some(position) = position else {
        return Err("ID utente non riconosciuto".into());
    };
    let mut account = obj_of(accounts.get(position));
    // Password dell'account: sha256 con sale opzionale, come drive.html.
    let password_meta = obj_of(account.get("password"));
    let Some(hash) = str_of(password_meta.get("hash")) else {
        return Err("Password Nexiquar non corretta".into());
    };
    let calculated = match str_of(password_meta.get("salt")) {
        Some(salt) => sha256_hex(&format!("{salt}:{password}:{salt}")),
        None => sha256_hex(password),
    };
    if !constant_time_eq(&calculated, &hash) {
        return Err("Password Nexiquar non corretta".into());
    }

    let index_crypto = obj_of(index.get("crypto"));
    let mut index_dirty = false;
    let master = if account.get("wrappedMasterKey").is_some_and(|v| !v.is_null()) {
        let iterations = iterations_of(&index_crypto);
        let salt_b64 = str_of(account.get("kdfSalt")).or_else(|| str_of(index_crypto.get("userSalt")));
        let key_user_id = str_or(account.get("keyUserId"), &user_id);
        let user_raw = derive_raw_key(password, &key_user_id, &unb64(salt_b64.as_deref()), iterations);
        if !constant_time_eq(&verifier(&user_raw), &str_or(account.get("keyVerifier"), "")) {
            return Err("Password Nexiquar non corretta".into());
        }
        aes_gcm_decrypt(&user_raw, &unb64(str_of(account.get("wrapIv")).as_deref()), &unb64(str_of(account.get("wrappedMasterKey")).as_deref()))?
    } else {
        let account_crypto = obj_of(account.get("crypto"));
        let mut meta = if account_crypto.get("userSalt").is_some_and(|v| !v.is_null()) { account_crypto } else { index_crypto.clone() };
        if meta.get("userSalt").is_none_or(Value::is_null) || meta.get("verifier").is_none_or(Value::is_null) {
            meta = obj_of(Some(&crea_crypto_meta(password, &str_or(account.get("keyUserId"), &user_id))?));
            if account.get("crypto").is_none_or(Value::is_null) {
                account.insert("crypto".into(), Value::Object(meta.clone()));
            }
            if index.get("crypto").is_none_or(Value::is_null) {
                if let Value::Object(map) = index {
                    map.insert("crypto".into(), Value::Object(meta.clone()));
                }
            }
            account.insert("kdfSalt".into(), meta.get("userSalt").cloned().unwrap_or(Value::Null));
            account.insert("keyVerifier".into(), meta.get("verifier").cloned().unwrap_or(Value::Null));
            if account.get("keyUserId").is_none_or(Value::is_null) {
                account.insert("keyUserId".into(), json!(user_id));
            }
            index_dirty = true;
        }
        prepara_chiave(
            &meta,
            password,
            &str_or(account.get("keyUserId"), &user_id),
            &[Some(raw.to_owned()), Some(raw_lower.clone()), str_of(account.get("username"))],
        )?
    };
    if master.len() != 32 {
        return Err("Chiave di cifratura dell'account non valida".into());
    }
    account.insert("ultimo_accesso".into(), json!(now_iso()));
    account.insert("accessi".into(), json!(lng_of(account.get("accessi")) + 1));
    let username = str_or(account.get("username"), &user_id);
    accounts[position] = Value::Object(account);
    if let Value::Object(map) = index {
        map.insert("accounts".into(), Value::Array(accounts));
        if index_dirty {
            map.insert("accountsSchema".into(), json!("nexiquar-account/v1"));
            map.insert("accountsUpdatedAt".into(), json!(now_iso()));
        }
    }
    Ok(Auth { username, master, index_dirty })
}

fn make_item(name: &str, plain_len: usize, encrypted_len: usize, owner: &str, message: &Value) -> Result<Value, String> {
    let file_id = str_of(obj_of(message.get("document")).get("file_id")).ok_or("Upload su NexiCloud non riuscito")?;
    Ok(json!({
        "id": nid(),
        "tipo": "file",
        "nome": name,
        "file": file_id,
        "fileId": file_id,
        "messageId": lng_of(message.get("message_id")),
        "genitore": Value::Null,
        "owner": owner,
        "size": plain_len,
        "mime": "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "caricato_da": owner,
        "upload_at": now_iso(),
        "creato_il": now_iso(),
        "encrypted": true,
        "enc": true,
        "encFormat": ENC_FORMAT,
        "maxPrivacy": true,
        "encryptedSize": encrypted_len,
        "preferito": false,
        "cestinato": false,
        "cestinato_il": Value::Null,
        "genitore_originale": Value::Null,
    }))
}

fn server_file_name() -> String {
    let random = random_bytes::<4>().map(u32::from_be_bytes).unwrap_or(0) as u64 % 2_176_782_336;
    format!("nexqenc_{}_{}.nexqenc", base36(now_ms()), base36(random))
}

fn success_message(name: &str) -> String {
    format!("☁ Salvato su NexiCloud: {name}")
}

// ---------- trasporto sincrono (nativo + test con fake) ----------

/// Le tre operazioni Telegram che servono, come `Tg.java`. Nei test è un
/// fake in memoria: nessun upload reale, nessuna credenziale.
#[cfg(any(not(target_arch = "wasm32"), test))]
trait Transport {
    /// Metodo Bot API con parametri form; ritorna `result`.
    fn method(&mut self, method: &str, params: &[(&str, &str)]) -> Result<Value, String>;
    /// `sendDocument`; ritorna il messaggio Telegram.
    fn upload(&mut self, bytes: &[u8], filename: &str, caption: &str) -> Result<Value, String>;
    /// `getFile` + download del file, con limite di dimensione.
    fn download(&mut self, file_id: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
}

/// Indice dal messaggio fissato: `(indice normalizzato, id messaggio fissato)`.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn load_index<T: Transport>(transport: &mut T) -> Result<(Value, i64), String> {
    let chat = transport.method("getChat", &[("chat_id", &config::chat_id())])?;
    let pinned = obj_of(chat.get("pinned_message"));
    let Some(file_id) = str_of(obj_of(pinned.get("document")).get("file_id")) else {
        return Ok((json!({"accounts": [], "items": []}), 0));
    };
    let bytes = transport.download(&file_id, MAX_DOWNLOAD)?;
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| "Indice NexiCloud non leggibile".to_string())?;
    Ok((normalize_index(&parsed), lng_of(pinned.get("message_id"))))
}

/// Riscrive l'indice (upload + pin, via il vecchio messaggio fissato) e
/// ritorna l'id del nuovo messaggio fissato.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn write_index<T: Transport>(transport: &mut T, index: &Value, pinned_message_id: i64) -> Result<i64, String> {
    let mut copy = index.clone();
    sync_compat(&mut copy);
    let bytes = serde_json::to_vec(&copy).map_err(|_| "Indice NexiCloud non scrivibile".to_string())?;
    let message = transport.upload(&bytes, &config::index_file(), "Nexiquar Cloud Drive - indice")?;
    let new_id = lng_of(message.get("message_id"));
    transport
        .method("pinChatMessage", &[("chat_id", &config::chat_id()), ("message_id", &new_id.to_string())])
        .map_err(|error| format!("Permesso \"Fissa messaggi\" mancante per il bot: {error}"))?;
    if pinned_message_id > 0 && pinned_message_id != new_id {
        let _ = transport.method("deleteMessage", &[("chat_id", &config::chat_id()), ("message_id", &pinned_message_id.to_string())]);
    }
    Ok(new_id)
}

/// Il salvataggio completo su trasporto sincrono: login, cifratura, upload
/// del file, poi indice riletto fresco e item aggiunto in merge (mai una
/// riscrittura cieca: account e item di altri restano).
#[cfg(any(not(target_arch = "wasm32"), test))]
fn save_with_transport<T: Transport>(transport: &mut T, username: &str, password: &str, name: &str, plain: &[u8]) -> Result<String, String> {
    if plain.len() > MAX_UPLOAD {
        return Err(format!("{name}: massimo 50 MB"));
    }
    let (mut index, pinned) = load_index(transport)?;
    let auth = authenticate(&mut index, username, password)?;
    if auth.index_dirty {
        write_index(transport, &index, pinned)?;
    }
    let encrypted = encrypt_nexqenc(plain, &auth.master)?;
    let message = transport.upload(&encrypted, &server_file_name(), "Nexiquar Cloud Drive")?;
    let item = make_item(name, plain.len(), encrypted.len(), &auth.username, &message)?;
    // Concorrenza: l'indice si rilegge appena prima di scrivere e l'item si
    // aggiunge in merge a quello fresco.
    let (mut fresh, fresh_pinned) = load_index(transport)?;
    merge_item(&mut fresh, item);
    write_index(transport, &fresh, fresh_pinned)?;
    Ok(success_message(name))
}

// ---------- trasporto nativo (ureq, come Tg.java) ----------

#[cfg(not(target_arch = "wasm32"))]
struct NativeTransport {
    agent: ureq::Agent,
}

#[cfg(not(target_arch = "wasm32"))]
impl NativeTransport {
    fn new() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            .timeout_global(Some(std::time::Duration::from_secs(190)))
            .http_status_as_error(false)
            .build()
            .into();
        NativeTransport { agent }
    }

    /// POST a un metodo Bot API con retry su rete/429/5xx, come `Tg.call`.
    /// Gli errori non contengono mai l'URL (che porta il token del bot).
    fn call(&self, method: &str, body: Vec<u8>, content_type: &str) -> Result<Value, String> {
        let url = format!("{}{method}", config::api_base());
        let mut retries = 3;
        loop {
            let response = self.agent.post(&url).header("Content-Type", content_type).send(&body);
            let mut response = match response {
                Ok(response) => response,
                Err(_) => {
                    if retries > 0 {
                        retries -= 1;
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        continue;
                    }
                    return Err("Telegram non raggiungibile: controlla la connessione e riprova.".into());
                }
            };
            let status = response.status().as_u16();
            let text = response.body_mut().with_config().limit(1024 * 1024).read_to_string().unwrap_or_default();
            let data: Option<Value> = serde_json::from_str(&text).ok();
            if let Some(data) = &data
                && bool_of(data.get("ok"))
                && data.get("result").is_some()
            {
                return Ok(data.get("result").cloned().unwrap_or(Value::Null));
            }
            let error_code = data.as_ref().map(|d| lng_of(d.get("error_code"))).filter(|c| *c > 0).unwrap_or(i64::from(status));
            if (error_code == 429 || error_code >= 500) && retries > 0 {
                retries -= 1;
                let retry_after = data.as_ref().map(|d| lng_of(obj_of(d.get("parameters")).get("retry_after"))).unwrap_or(0);
                let wait_ms = if error_code == 429 { (retry_after.saturating_mul(1000)).clamp(1000, 60_000) as u64 } else { 800 };
                std::thread::sleep(std::time::Duration::from_millis(wait_ms));
                continue;
            }
            let description = data.as_ref().and_then(|d| str_of(d.get("description")));
            return Err(description.unwrap_or_else(|| format!("HTTP {status}")));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn form_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn path_encode(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for NativeTransport {
    fn method(&mut self, method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
        let body = params.iter().map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value))).collect::<Vec<_>>().join("&");
        self.call(method, body.into_bytes(), "application/x-www-form-urlencoded")
    }

    fn upload(&mut self, bytes: &[u8], filename: &str, caption: &str) -> Result<Value, String> {
        let boundary = format!("----NexiquarDrive{}", now_ms());
        let mut body = Vec::new();
        let mut part = |name: &str, filename: Option<&str>, data: &[u8]| {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
            if let Some(filename) = filename {
                body.extend_from_slice(format!("; filename=\"{}\"", filename.replace('"', "")).as_bytes());
            }
            body.extend_from_slice(b"\r\n");
            if filename.is_some() {
                body.extend_from_slice(b"Content-Type: application/octet-stream\r\n");
            }
            body.extend_from_slice(b"\r\n");
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        };
        part("chat_id", None, config::chat_id().as_bytes());
        part("caption", None, caption.as_bytes());
        part("document", Some(filename), bytes);
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        self.call("sendDocument", body, &format!("multipart/form-data; boundary={boundary}"))
    }

    fn download(&mut self, file_id: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        let info = self.method("getFile", &[("file_id", file_id)])?;
        let Some(path) = str_of(info.get("file_path")) else {
            return Err("Percorso file Telegram non disponibile".into());
        };
        let url = format!("{}{}", config::file_base(), path.trim_start_matches('/').split('/').map(path_encode).collect::<Vec<_>>().join("/"));
        let mut response = self.agent.get(&url).call().map_err(|_| "Telegram non raggiungibile: controlla la connessione e riprova.".to_string())?;
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(format!("Download non riuscito (HTTP {status})"));
        }
        let bytes = response.body_mut().with_config().limit((max_bytes + 1) as u64).read_to_vec().map_err(|_| "Download non riuscito".to_string())?;
        if bytes.len() > max_bytes {
            return Err(format!("Il file supera {} MB", max_bytes / 1048576));
        }
        Ok(bytes)
    }
}

// ---------- trasporto web (fetch, come drive.html) ----------

#[cfg(target_arch = "wasm32")]
async fn sleep_ms(ms: i32) {
    let Some(window) = web_sys::window() else { return };
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[cfg(target_arch = "wasm32")]
async fn fetch_response(url: &str, init: &web_sys::RequestInit) -> Result<web_sys::Response, String> {
    use wasm_bindgen::JsCast as _;
    let window = web_sys::window().ok_or("Browser non disponibile")?;
    let request = web_sys::Request::new_with_str_and_init(url, init).map_err(|_| "Richiesta non valida".to_string())?;
    let response = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| "Telegram non raggiungibile: controlla la connessione e riprova.".to_string())?;
    response.dyn_into::<web_sys::Response>().map_err(|_| "Risposta non valida".to_string())
}

#[cfg(target_arch = "wasm32")]
fn form_data(params: &[(&str, &str)]) -> Result<web_sys::FormData, String> {
    let form = web_sys::FormData::new().map_err(|_| "Browser non disponibile".to_string())?;
    for (key, value) in params {
        form.append_with_str(key, value).map_err(|_| "Richiesta non valida".to_string())?;
    }
    Ok(form)
}

/// Metodo Bot API via `fetch` con retry su rete/429/5xx, come il sito.
/// Gli errori non contengono mai l'URL (che porta il token del bot).
#[cfg(target_arch = "wasm32")]
async fn web_call(method: &str, form: web_sys::FormData) -> Result<Value, String> {
    let url = format!("{}{method}", config::api_base());
    let mut retries = 3;
    loop {
        let init = web_sys::RequestInit::new();
        init.set_method("POST");
        init.set_body(&form);
        let response = match fetch_response(&url, &init).await {
            Ok(response) => response,
            Err(error) => {
                if retries > 0 {
                    retries -= 1;
                    sleep_ms(600).await;
                    continue;
                }
                return Err(error);
            }
        };
        let status = response.status();
        let text = match response.text() {
            Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|value| value.as_string()).unwrap_or_default(),
            Err(_) => String::new(),
        };
        let data: Option<Value> = serde_json::from_str(&text).ok();
        if let Some(data) = &data
            && bool_of(data.get("ok"))
            && data.get("result").is_some()
        {
            return Ok(data.get("result").cloned().unwrap_or(Value::Null));
        }
        let error_code = data.as_ref().map(|d| lng_of(d.get("error_code"))).filter(|c| *c > 0).unwrap_or(i64::from(status));
        if (error_code == 429 || error_code >= 500) && retries > 0 {
            retries -= 1;
            let retry_after = data.as_ref().map(|d| lng_of(obj_of(d.get("parameters")).get("retry_after"))).unwrap_or(0);
            let wait_ms = if error_code == 429 { (retry_after.saturating_mul(1000)).clamp(1000, 60_000) as i32 } else { 800 };
            sleep_ms(wait_ms).await;
            continue;
        }
        let description = data.as_ref().and_then(|d| str_of(d.get("description")));
        return Err(description.unwrap_or_else(|| format!("HTTP {status}")));
    }
}

#[cfg(target_arch = "wasm32")]
async fn web_method(method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    web_call(method, form_data(params)?).await
}

#[cfg(target_arch = "wasm32")]
async fn web_upload(bytes: &[u8], filename: &str, caption: &str) -> Result<Value, String> {
    let form = form_data(&[("chat_id", &config::chat_id()), ("caption", caption)])?;
    let array = js_sys::Array::new();
    array.push(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/octet-stream");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&array, &options).map_err(|_| "Browser non disponibile".to_string())?;
    form.append_with_blob_and_filename("document", &blob, filename).map_err(|_| "Richiesta non valida".to_string())?;
    web_call("sendDocument", form).await
}

#[cfg(target_arch = "wasm32")]
async fn web_download(file_id: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let info = web_method("getFile", &[("file_id", file_id)]).await?;
    let Some(path) = str_of(info.get("file_path")) else {
        return Err("Percorso file Telegram non disponibile".into());
    };
    let encoded = path
        .trim_start_matches('/')
        .split('/')
        .map(|segment| js_sys::encode_uri_component(segment).as_string().unwrap_or_else(|| segment.to_owned()))
        .collect::<Vec<_>>()
        .join("/");
    // Come drive.html: prima il proxy same-origin del sito, poi diretto.
    let urls = [format!("/telegram-file/{encoded}"), format!("{}{encoded}", config::file_base())];
    let mut last_error = "Download non riuscito".to_string();
    for url in &urls {
        let init = web_sys::RequestInit::new();
        init.set_method("GET");
        let response = match fetch_response(url, &init).await {
            Ok(response) => response,
            Err(error) => {
                last_error = error;
                continue;
            }
        };
        if !response.ok() {
            last_error = format!("Download non riuscito (HTTP {})", response.status());
            continue;
        }
        let buffer = match response.array_buffer() {
            Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await,
            Err(_) => Err(wasm_bindgen::JsValue::NULL),
        };
        match buffer {
            Ok(buffer) => {
                let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                if bytes.len() > max_bytes {
                    return Err(format!("Il file supera {} MB", max_bytes / 1048576));
                }
                return Ok(bytes);
            }
            Err(_) => last_error = "Download non riuscito".into(),
        }
    }
    Err(last_error)
}

#[cfg(target_arch = "wasm32")]
async fn web_load_index() -> Result<(Value, i64), String> {
    let chat = web_method("getChat", &[("chat_id", &config::chat_id())]).await?;
    let pinned = obj_of(chat.get("pinned_message"));
    let Some(file_id) = str_of(obj_of(pinned.get("document")).get("file_id")) else {
        return Ok((json!({"accounts": [], "items": []}), 0));
    };
    let bytes = web_download(&file_id, MAX_DOWNLOAD).await?;
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| "Indice NexiCloud non leggibile".to_string())?;
    Ok((normalize_index(&parsed), lng_of(pinned.get("message_id"))))
}

#[cfg(target_arch = "wasm32")]
async fn web_write_index(index: &Value, pinned_message_id: i64) -> Result<i64, String> {
    let mut copy = index.clone();
    sync_compat(&mut copy);
    let bytes = serde_json::to_vec(&copy).map_err(|_| "Indice NexiCloud non scrivibile".to_string())?;
    let message = web_upload(&bytes, &config::index_file(), "Nexiquar Cloud Drive - indice").await?;
    let new_id = lng_of(message.get("message_id"));
    web_method("pinChatMessage", &[("chat_id", &config::chat_id()), ("message_id", &new_id.to_string())])
        .await
        .map_err(|error| format!("Permesso \"Fissa messaggi\" mancante per il bot: {error}"))?;
    if pinned_message_id > 0 && pinned_message_id != new_id {
        let _ = web_method("deleteMessage", &[("chat_id", &config::chat_id()), ("message_id", &pinned_message_id.to_string())]).await;
    }
    Ok(new_id)
}

/// Il salvataggio completo sul web: stessi passi di `save_with_transport`.
#[cfg(target_arch = "wasm32")]
async fn save_web(username: &str, password: &str, name: &str, plain: &[u8]) -> Result<String, String> {
    if plain.len() > MAX_UPLOAD {
        return Err(format!("{name}: massimo 50 MB"));
    }
    let (mut index, pinned) = web_load_index().await?;
    let auth = authenticate(&mut index, username, password)?;
    if auth.index_dirty {
        web_write_index(&index, pinned).await?;
    }
    let encrypted = encrypt_nexqenc(plain, &auth.master)?;
    let message = web_upload(&encrypted, &server_file_name(), "Nexiquar Cloud Drive").await?;
    let item = make_item(name, plain.len(), encrypted.len(), &auth.username, &message)?;
    let (mut fresh, fresh_pinned) = web_load_index().await?;
    merge_item(&mut fresh, item);
    web_write_index(&fresh, fresh_pinned).await?;
    Ok(success_message(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const USER: &str = "mattia";
    const PASS: &str = "segreta";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Vettori calcolati fuori da questo codice (hashlib/hmac di Python):
    /// materiale `password + "\0" + userId`, PBKDF2-HMAC-SHA256, verifier HMAC.
    #[test]
    fn derive_and_verifier_match_reference_vectors() {
        let salt: Vec<u8> = (0u8..16).collect();
        let raw = derive_raw_key(PASS, USER, &salt, 1000);
        assert_eq!(hex(&raw), "1fb4196a3ab3e8990ea362382951decc29734989aa9ea444786e92f25636bd3c");
        assert_eq!(verifier(&raw), "juIZmOFlswM14UcMrkHwN5Dn8e2t0zWZeAcyCJqJSZQ=");
        assert_eq!(sha256_hex(PASS), "609d2a80d62342ee29d8014ce22749ecf04cfea376ff79325f0b90c2d3e868ed");
    }

    #[test]
    fn nexqenc_roundtrip_is_max_privacy() {
        let master = [7u8; 32];
        let encrypted = encrypt_nexqenc(b"contenuto docx finto", &master).unwrap();
        assert_eq!(&encrypted[..8], MAGIC);
        let header_len = u32::from_be_bytes([encrypted[8], encrypted[9], encrypted[10], encrypted[11]]) as usize;
        let header: Value = serde_json::from_slice(&encrypted[12..12 + header_len]).unwrap();
        assert_eq!(header["format"], ENC_FORMAT);
        assert!(header["companyWrappedKey"].is_null(), "maxPrivacy: nessuna chiave company");
        assert_eq!(decrypt_nexqenc(&encrypted, &master).unwrap(), b"contenuto docx finto");
        assert!(decrypt_nexqenc(&encrypted, &[8u8; 32]).is_err());
    }

    /// Indice finto con un account meta-crypto (1000 iterazioni, per velocità)
    /// e un item di un altro utente che non deve perdersi.
    fn fixture_index() -> (Value, Vec<u8>) {
        let salt: Vec<u8> = (0u8..16).collect();
        let master = derive_raw_key(PASS, USER, &salt, 1000).to_vec();
        let index = json!({
            "accounts": [{
                "id": 1, "username": USER, "nome": USER, "email": "",
                "password": {"alg": "sha256", "hash": sha256_hex(PASS)},
                "crypto": {
                    "v": 1, "userSalt": B64.encode(&salt), "verifier": verifier(&master),
                    "kdf": {"name": "PBKDF2", "hash": "SHA-256", "iterations": 1000},
                    "companyPublicKey": config::COMPANY_PUBLIC_KEY_SPKI,
                },
                "accessi": 3,
            }],
            "items": [{
                "id": "altro1", "tipo": "file", "nome": "di-altri.txt", "owner": "qualcun-altro",
                "file": "file-altro", "messageId": 42, "size": 10, "mime": "text/plain",
                "encrypted": true, "encFormat": ENC_FORMAT, "maxPrivacy": false,
            }],
        });
        (index, master)
    }

    /// Trasporto fake: indice in memoria, upload registrati. Durante l'upload
    /// del documento simula una scrittura concorrente (un altro item e un
    /// altro account compaiono nell'indice) per provare il merge.
    struct Fake {
        index: Value,
        pinned: i64,
        next_message: i64,
        files: HashMap<String, Vec<u8>>,
        document_uploads: Vec<Vec<u8>>,
    }

    impl Fake {
        fn new(index: Value) -> Self {
            Fake { index, pinned: 100, next_message: 200, files: HashMap::new(), document_uploads: Vec::new() }
        }
    }

    impl Transport for Fake {
        fn method(&mut self, method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
            match method {
                "getChat" => Ok(json!({"pinned_message": {"message_id": self.pinned, "document": {"file_id": "index-file"}}})),
                "pinChatMessage" => {
                    self.pinned = params.iter().find(|(k, _)| *k == "message_id").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
                    Ok(json!(true))
                }
                "deleteMessage" => Ok(json!(true)),
                other => Err(format!("metodo inatteso {other}")),
            }
        }

        fn upload(&mut self, bytes: &[u8], filename: &str, _caption: &str) -> Result<Value, String> {
            self.next_message += 1;
            let message_id = self.next_message;
            let file_id = format!("file-{message_id}");
            if filename == config::index_file() {
                self.index = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
            } else {
                self.document_uploads.push(bytes.to_vec());
                self.files.insert(file_id.clone(), bytes.to_vec());
                // Scrittura concorrente: mentre caricavamo, qualcun altro ha
                // aggiunto un item e un account all'indice.
                if let Value::Object(map) = &mut self.index {
                    let mut items = arr_of(map.get("items"));
                    items.push(json!({"id": "concorrente1", "tipo": "cartella", "nome": "Concorrente", "owner": "qualcun-altro"}));
                    map.insert("items".into(), Value::Array(items));
                    let mut accounts = arr_of(map.get("accounts"));
                    accounts.push(json!({"id": 2, "username": "nuovo-utente"}));
                    map.insert("accounts".into(), Value::Array(accounts));
                }
            }
            Ok(json!({"message_id": message_id, "document": {"file_id": file_id}}))
        }

        fn download(&mut self, file_id: &str, _max_bytes: usize) -> Result<Vec<u8>, String> {
            if file_id == "index-file" {
                serde_json::to_vec(&self.index).map_err(|e| e.to_string())
            } else {
                self.files.get(file_id).cloned().ok_or_else(|| "file sconosciuto".into())
            }
        }
    }

    #[test]
    fn save_merges_into_fresh_index_without_losing_others() {
        let (index, master) = fixture_index();
        let mut fake = Fake::new(index);
        let message = save_with_transport(&mut fake, USER, PASS, "Documento.docx", b"docx-finto").unwrap();
        assert_eq!(message, "☁ Salvato su NexiCloud: Documento.docx");

        // Il file caricato è nexqenc-v1 e si riapre con la chiave utente.
        assert_eq!(fake.document_uploads.len(), 1);
        assert_eq!(decrypt_nexqenc(&fake.document_uploads[0], &master).unwrap(), b"docx-finto");

        // Indice finale: item nuovo + item preesistente + item concorrente,
        // account originale + account concorrente, compat folders/files.
        let items = arr_of(fake.index.get("items"));
        let names: Vec<String> = items.iter().filter_map(|item| str_of(item.get("nome"))).collect();
        assert!(names.contains(&"Documento.docx".to_string()), "{names:?}");
        assert!(names.contains(&"di-altri.txt".to_string()), "{names:?}");
        assert!(names.contains(&"Concorrente".to_string()), "{names:?}");
        let accounts = arr_of(fake.index.get("accounts"));
        assert_eq!(accounts.len(), 2);
        let saved = items.iter().find(|item| str_of(item.get("nome")).as_deref() == Some("Documento.docx")).unwrap();
        assert_eq!(saved["owner"], USER);
        assert_eq!(saved["maxPrivacy"], true);
        assert_eq!(saved["encFormat"], ENC_FORMAT);
        assert_eq!(saved["size"], 10);
        assert!(saved["genitore"].is_null());
        let files = arr_of(fake.index.get("files"));
        assert!(files.iter().any(|file| str_of(file.get("name")).as_deref() == Some("Documento.docx")));
        assert_eq!(arr_of(fake.index.get("folders")).len(), 1);
    }

    #[test]
    fn wrong_password_and_unknown_user_are_rejected() {
        let (index, _master) = fixture_index();
        let mut fake = Fake::new(index.clone());
        let error = save_with_transport(&mut fake, USER, "sbagliata", "Documento.docx", b"x").unwrap_err();
        assert!(error.contains("Password"), "{error}");
        assert!(fake.document_uploads.is_empty());
        let mut fake = Fake::new(index);
        let error = save_with_transport(&mut fake, "sconosciuto", PASS, "Documento.docx", b"x").unwrap_err();
        assert!(error.contains("non riconosciuto"), "{error}");
    }

    #[test]
    fn wrapped_master_key_account_authenticates() {
        let salt: Vec<u8> = (16u8..32).collect();
        let master = [9u8; 32];
        let user_raw = derive_raw_key(PASS, USER, &salt, 1000);
        let wrap_iv = [3u8; 12];
        let wrapped = aes_gcm_encrypt(&user_raw, &wrap_iv, &master).unwrap();
        let mut index = json!({
            "crypto": {"kdf": {"iterations": 1000}, "userSalt": B64.encode(&salt)},
            "accounts": [{
                "id": 1, "username": USER, "email": "",
                "password": {"alg": "sha256", "hash": sha256_hex(PASS)},
                "keyUserId": USER, "kdfSalt": B64.encode(&salt),
                "keyVerifier": verifier(&user_raw),
                "wrapIv": B64.encode(wrap_iv), "wrappedMasterKey": B64.encode(wrapped),
            }],
            "items": [],
        });
        let auth = authenticate(&mut index, USER, PASS).unwrap();
        assert_eq!(auth.master, master);
        assert!(!auth.index_dirty);
    }

    #[test]
    fn merge_item_does_not_duplicate_on_retry() {
        let (mut index, _master) = fixture_index();
        let item = json!({"id": "nuovo1", "tipo": "file", "nome": "a.docx", "owner": USER, "file": "f1", "messageId": 7});
        merge_item(&mut index, item.clone());
        merge_item(&mut index, item);
        let count = arr_of(index.get("items")).iter().filter(|i| str_of(i.get("id")).as_deref() == Some("nuovo1")).count();
        assert_eq!(count, 1);
    }
}
