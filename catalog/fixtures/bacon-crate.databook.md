---
"@context":
  id: "@id"
  "@vocab": "https://the-dock.example/ns#"
  profile: {"@type": "@id"}
  requirement: {"@type": "@id"}
id: https://northfield-provisions.example/declarations/bacon-07
type: databook
title: "What does the bacon crate need to stay cold?"
version: "1.0.0"
created: "2026-12-08"
profile: https://the-dock.example/catalog/profiles/storage-requirement/1.0.0
requirement: https://northfield-provisions.example/declarations/bacon-07#requirement
---

# What does the bacon crate need to stay cold?

Northfield Provisions is a fictional shipper outside the Dock. It sends a 400 kg crate of bacon and asks for 32–41 °F for 48 hours after the handover. The declaration below uses the [storage requirement profile](../profiles/storage-requirement-1.0.0.databook.md) and states its unit. Every name and value in this fixture is made up for the example.

```turtle
<!-- databook:id: requirement -->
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

A receiving dock that works in Celsius can ask the [catalog](../catalog.databook.md) for a transformer. The [Fahrenheit-to-Celsius profile](../profiles/temperature-fahrenheit-to-celsius-1.0.0.databook.md) turns this range into 0–5 °C.
