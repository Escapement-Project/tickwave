//! Open an address…'s form.

/// Open an address…'s form: the Open page's two fields, and why the last Open was refused.
#[derive(Default)]
pub struct AddressForm {
    pub recording: String,
    pub sidecar: String,
    pub problem: Option<String>,
    /// The form's first frame has put the keyboard in the recording's field.
    pub focused: bool,
}

/// What Open an address… says to a field that holds no address.
pub const NOT_AN_ADDRESS: &str = "Give an address starting http:// or https://.";
