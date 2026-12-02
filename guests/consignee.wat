(module
  (func (export "accept-custody") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
  (func (export "inspect") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
  (func (export "accept-loan") (param $offered i64) (param $matches i64) (param i64 i64) (result i32)
    (i32.or (i64.eqz (local.get $offered)) (i64.eqz (local.get $matches))))
)
