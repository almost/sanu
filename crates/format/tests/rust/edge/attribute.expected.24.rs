#[derive(
  Debug,
  Clone,
  PartialEq,
  Eq,
  Hash,
  PartialOrd,
  Ord,
  Default
)]
#[cfg_attr(
  target_family =
    "wasm",
  wasm_bindgen(
    js_name =
    "diffFiles")
)]
pub struct S;
