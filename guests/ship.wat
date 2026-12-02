(module
  (func (export "book-slot") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.gt_s (local.get $a) (local.get $b)))
  (func (export "sail") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
  (func (export "arrive") (param $a i64) (param $b i64) (param $c i64) (param $d i64) (result i32)
    (i64.ne (local.get $a) (local.get $b)))
)
