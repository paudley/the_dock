(module
  ;; Export checks that the issuer supplied a signed declaration with a positive mass.
  (func (export "clear-export")
    (param $signed i64) (param $declared_kg i64) (param i64 i64) (result i32)
    (i32.or (i64.eqz (local.get $signed))
            (i64.le_s (local.get $declared_kg) (i64.const 0))))

  ;; A recorded weighing must agree. The absence of a weighing is explicit.
  (func (export "release-import")
    (param $importer_matches i64) (param $declared_kg i64)
    (param $has_weighing i64) (param $weighed_kg i64) (result i32)
    (i32.or (i64.eqz (local.get $importer_matches))
            (i32.and (i64.ne (local.get $has_weighing) (i64.const 0))
                     (i64.ne (local.get $declared_kg) (local.get $weighed_kg)))))

  ;; A restricted crate clears only when this station opened its sealed inventory, the opened
  ;; inventory matches the signed declaration and any loan paperwork covers that revision.
  (func (export "inspect-inventory")
    (param $required i64) (param $opened i64) (param $loan_ready i64) (param $bound i64) (result i32)
    (i32.or
      (i32.or (i64.lt_s (local.get $opened) (local.get $required))
              (i64.eqz (local.get $bound)))
      (i64.eqz (local.get $loan_ready))))
)
