use bytes::Bytes;
use model::util::json_formatter::JsonFormatter;

pub fn format_json(json: &str, ident: usize) -> String {
    let mut formatter = JsonFormatter::new(ident);
    let mut formatted_bytes = formatter.format_bytes(Bytes::from(json.to_owned())).to_vec();
    formatted_bytes.extend_from_slice(&JsonFormatter::finish());

    String::from_utf8_lossy(&formatted_bytes).to_string()
}
