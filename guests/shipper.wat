(module
  (func (export "declare") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.lt_s (local.get $a) (local.get $b)))
  (func (export "inspect") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
  (func (export "authorize-loan") (param $declared i64) (param $loan i64) (param i64 i64) (result i32)
    (i32.or (i64.eqz (local.get $declared)) (i64.eqz (local.get $loan))))
)
