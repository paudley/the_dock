(module
  (func (export "reserve-bay") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.gt_s (local.get $a) (local.get $b)))
  (func (export "secure-staging") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.gt_s (local.get $a) (local.get $b)))
  (func (export "receive") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
)
