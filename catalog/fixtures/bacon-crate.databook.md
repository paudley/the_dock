---
id: https://northfield-provisions.example/declarations/bacon-07
title: "What does the bacon crate need to stay cold?"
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

# What does the bacon crate need to stay cold?

Northfield Provisions is a fictional shipper outside the Dock. It sends a 400 kg crate of bacon and asks for 32–41 °F for 48 hours after the handover. The declaration below uses the [storage requirement profile](../profiles/storage-requirement-v1.databook.md) and states its unit. Every name and value in this fixture is made up for the example.

```turtle
<!-- databook:id: requirement -->
<!-- databook:label: The crate's storage requirement -->
@prefix dock: <https://the-dock.example/ns#> .

<https://northfield-provisions.example/crates/bacon-07#requirement> a dock:StorageRequirement ;
    dock:crate <https://northfield-provisions.example/crates/bacon-07> ;
    dock:cargo "bacon" ;
    dock:quantity 400 ;
    dock:quantityUnit dock:Kilogram ;
    dock:temperatureUnit dock:Fahrenheit ;
    dock:lowerBound 32 ;
    dock:upperBound 41 ;
    dock:interval [ dock:fromHour 0 ; dock:toHour 48 ] .
```

A receiving dock that works in Celsius can ask the [catalog](../catalog.databook.md) for a transformer. The [Fahrenheit-to-Celsius profile](../profiles/temperature-fahrenheit-to-celsius-v1.databook.md) turns this range into 0–5 °C.
