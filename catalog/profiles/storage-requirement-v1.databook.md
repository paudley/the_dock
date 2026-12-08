---
id: https://the-dock.example/catalog/profiles/storage-requirement/1.0.0
title: "How does a crate state its storage temperature?"
type: databook
version: 1.0.0
created: 2026-12-08
description: >
  The properties a crate's storage requirement must carry, with SHACL shapes
  and a worked example. A proposal for this example.
domain: https://the-dock.example/ns#
shapes:
  - https://the-dock.example/ns#StorageRequirementShape
  - https://the-dock.example/ns#IntervalShape
process:
  transformer: "Hand-authored for this example"
  transformer_type: human
  inputs:
    - iri: https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md
      role: reference
      description: "DataBook format reference, pinned revision"
---

# How does a crate state its storage temperature?

A shipper outside the Dock sends a crate of bacon. The paperwork says to keep it between 32 and 41 °F for 48 hours after the handover. A receiving dock has to answer one question before it accepts the crate: can the cold storage it has keep the cargo inside that range for that long? This profile says what the shipper must write down so that any dock can ask that question the same way.

## What a requirement contains

A storage requirement is one RDF node of type `StorageRequirement`. It names five things.

| Part | Property | What it means |
|---|---|---|
| The crate | `crate` | The IRI the shipper uses for this crate. A dock decides separately whether it will register it. |
| The cargo | `cargo` | A short label for what is inside, such as `bacon`. |
| The quantity | `quantity`, `quantityUnit` | How much cargo the crate holds, with a mass unit. This version accepts `Kilogram`. |
| The bounds | `lowerBound`, `upperBound`, `temperatureUnit` | An inclusive temperature range for the cargo itself. The profile accepts whole-degree bounds in `Fahrenheit` or `Celsius`. |
| The interval | `interval` | A node with `fromHour` and `toHour`, counted in whole hours from the handover. The range applies throughout it. |

The unit is part of the requirement. A bound without a unit is not a smaller version of the requirement. It is a different question, and a receiving dock has to send it back to the shipper. A shipper who writes `32` and `41` cannot expect the dock to guess that they are Fahrenheit.

This profile describes the shipper's requirement. It says nothing about what the dock can offer, about authority to accept the crate, or about who is responsible if the cargo warms. The fixture values in this profile are fictional and belong to this example. Both the vocabulary and the shapes are proposals for testing a profile catalog. They are not a group specification.

## Check a requirement

The shapes block below is Turtle. `StorageRequirementShape` targets every `StorageRequirement` and checks the five parts. The temperature unit must be present and must be one of the two named units. The lower bound must not exceed the upper bound. The interval must end after it starts.

```shacl
<!-- databook:id: shapes -->
<!-- databook:label: Storage requirement shapes -->
@prefix dock: <https://the-dock.example/ns#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

dock:StorageRequirementShape a sh:NodeShape ;
    sh:targetClass dock:StorageRequirement ;
    sh:property [ sh:path dock:crate ; sh:nodeKind sh:IRI ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:cargo ; sh:datatype xsd:string ; sh:minLength 1 ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:quantity ; sh:datatype xsd:integer ; sh:minInclusive 1 ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:quantityUnit ; sh:in ( dock:Kilogram ) ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:temperatureUnit ; sh:in ( dock:Fahrenheit dock:Celsius ) ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:lowerBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ; sh:lessThanOrEquals dock:upperBound ] ;
    sh:property [ sh:path dock:upperBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:interval ; sh:node dock:IntervalShape ; sh:minCount 1 ; sh:maxCount 1 ] .

dock:IntervalShape a sh:NodeShape ;
    sh:property [ sh:path dock:fromHour ; sh:datatype xsd:integer ; sh:minInclusive 0 ; sh:minCount 1 ; sh:maxCount 1 ; sh:lessThan dock:toHour ] ;
    sh:property [ sh:path dock:toHour ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] .
```

## A worked example

The bacon crate asks for 32–41 °F from hour 0 to hour 48. The example uses the same identifiers as the [Fahrenheit fixture](../fixtures/bacon-crate.databook.md). The fixture repeats this block. A copy that leaves out `temperatureUnit` fails `StorageRequirementShape` on that property alone, as the [missing-unit fixture](../fixtures/bacon-crate-missing-unit.databook.md) shows.

```turtle
<!-- databook:id: worked-example -->
<!-- databook:label: The bacon crate's requirement in Fahrenheit -->
@prefix dock: <https://the-dock.example/ns#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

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

## Recover this profile later

This profile has the IRI in its header and the version `1.0.0`. The [catalog](../catalog.databook.md) lists the digest of its exact bytes. A reader who fetches the IRI and computes `sha256` over the response gets the value the catalog recorded, or knows the bytes have changed. The [catalog guide](../../docs/catalog.md) gives the steps.

Kurt Cagle's [DataBook format reference](https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md) supplies the document and addressable-block conventions.
