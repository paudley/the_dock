(module
  (func (export "lift") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.gt_s (local.get $a) (local.get $b)))
  (func (export "finish-lift") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
)
