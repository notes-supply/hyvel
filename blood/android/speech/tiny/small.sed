s/^#!\[deny\(unsafe_code\)\]/#![feature(optimize_attribute)]\n&/
/^    e\.push_str\(/d
s/static ZERO_BIAS: \[f32; 4096\] = \[0\.0; 4096\];/use crate::pool::ZEROS as ZERO_BIAS;/
s/let v: f32 = s\.parse\(\)\.map_err\(\|_\| SETTING\)\?;/let v = crate::tinypar::decimal(s).ok_or(SETTING)?;/
