//! `org.eclipse.elk.core.util`: the box layouter and the `ElkUtil` helpers.

pub(crate) mod adapters;
pub(crate) mod box_layout_provider;
pub(crate) mod elk_util;

/// Implements the step oracle's JSON reading and writing for Java enums
/// declared outside `layered/options.rs` (the constant's name).
macro_rules! java_enum_json {
    ($($t:ty),*) => {$(
        #[cfg(test)]
        impl $crate::elk::layered::state::JsonValue for $t {
            fn from_json(
                j: &$crate::elk::json::Json,
                _: &$crate::elk::layered::state::LoadCx,
            ) -> Result<Self, String> {
                use $crate::elk::layered::options::JavaEnum;
                let s = j
                    .as_str()
                    .ok_or_else(|| format!("expected an enum constant, got {j}"))?;
                <$t>::from_name(s).ok_or_else(|| format!("unknown {} {s}", stringify!($t)))
            }
            fn to_json(
                &self,
                _: &$crate::elk::layered::state::DumpCx,
            ) -> $crate::elk::json::Json {
                use $crate::elk::layered::options::JavaEnum;
                $crate::elk::json::Json::Str(self.name().to_string())
            }
        }
    )*};
}
pub(crate) use java_enum_json;
