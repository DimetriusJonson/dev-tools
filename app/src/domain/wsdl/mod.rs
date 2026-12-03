pub mod context;
pub mod import;
pub mod localize;
pub mod page;
pub mod parser;
pub mod store;
pub mod types;
pub mod ui;
pub mod util;
pub mod xsd;

/// A WSDL file never grows past 5 MB, so the whole document fits in memory
/// and the parser can index it in one pass.
pub const MAX_WSDL_BYTES: usize = 5 * 1024 * 1024;

/// Fetching a WSDL takes no longer than this. The REST client's own timeout is
/// longer on purpose, so a slow server shows up as a WSDL import error.
pub const FETCH_TIMEOUT_SECONDS: u32 = 30;

/// A request template nests this many element levels before it is refused.
pub const MAX_TEMPLATE_DEPTH: u8 = 32;

/// A request template stops after this many elements; the rest becomes a comment.
pub const MAX_TEMPLATE_ELEMENTS: usize = 2000;

/// The WSDL document itself is refused above this many elements.
pub const MAX_WSDL_ELEMENTS: usize = 20000;

/// The SOAP version an endpoint and an operation carry through to execution.
pub const SOAP_VERSION_11: &str = "1.1";
pub const SOAP_VERSION_12: &str = "1.2";

/// The WSDL 1.1 namespace every structural element belongs to.
pub const WSDL_NAMESPACE: &str = "http://schemas.xmlsoap.org/wsdl/";

/// WSDL 2.0 is refused: its structure differs enough that reading it as 1.1
/// would report a document that does not exist.
pub const WSDL2_NAMESPACE: &str = "http://www.w3.org/2002/wsdl/";

/// The SOAP 1.1 transport namespace, which also decides the headers of a call.
pub const SOAP_NAMESPACE: &str = "http://schemas.xmlsoap.org/wsdl/soap/";

/// The SOAP 1.2 transport namespace.
pub const SOAP12_NAMESPACE: &str = "http://schemas.xmlsoap.org/wsdl/soap12/";

/// The XML Schema namespace the type tree of a WSDL is written in.
pub const XSD_NAMESPACE: &str = "http://www.w3.org/2001/XMLSchema";

/// The namespace of the envelope the body fragment is wrapped in.
pub const SOAP_ENVELOPE_NS: &str = "http://schemas.xmlsoap.org/soap/envelope/";

/// Separator inside generated ids: a file, a service and an operation are named
/// by path, so the same WSDL imported twice keeps the state of its operations.
pub const ID_SEPARATOR: &str = "::";
