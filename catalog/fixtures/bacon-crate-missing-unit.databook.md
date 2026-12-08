---
id: https://northfield-provisions.example/declarations/bacon-07-missing-unit
title: "Which unit does the bacon range use?"
type: databook
version: 1.0.0
created: 2026-12-08
description: >
  A fictional shipper's storage requirement for one crate of bacon.
domain: https://the-dock.example/ns#
shapes:
  - https://the-dock.example/ns#StorageRequirementShape
process:
  transformer: "Shipper's dispatch office (fictional)"
  transformer_type: human
  inputs:
    - iri: https://the-dock.example/catalog/profiles/storage-requirement/1.0.0
      role: constraint
      description: "The profile this declaration is written to satisfy"
---

# Which unit does the bacon range use?

This copy of the bacon declaration leaves out the temperature unit. A reader sees the numbers 32 and 41 and cannot tell whether they are degrees Fahrenheit, degrees Celsius or something else. The declaration fails the storage requirement shapes on `temperatureUnit`. A receiving dock has to send it back to the shipper before it can compare it with anything. The header lists the storage requirement shape because that is the shape this negative fixture is written to fail.

```turtle
<!-- databook:id: requirement -->
<!-- databook:label: The crate's storage requirement -->
@prefix dock: <https://the-dock.example/ns#> .

<https://northfield-provisions.example/crates/bacon-07#requirement> a dock:StorageRequirement ;
    dock:crate <https://northfield-provisions.example/crates/bacon-07> ;
    dock:cargo "bacon" ;
    dock:quantity 400 ;
    dock:quantityUnit dock:Kilogram ;
    dock:lowerBound 32 ;
    dock:upperBound 41 ;
    dock:interval [ dock:fromHour 0 ; dock:toHour 48 ] .
```

The [storage requirement profile](../profiles/storage-requirement-v1.databook.md) explains why the unit is required.
