---
id: https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0
title: "Can a Fahrenheit storage requirement become a Celsius one?"
type: transformer-library
version: 1.0.0
created: 2026-12-08
description: >
  A transformer library with one named transform that converts a whole-degree
  Fahrenheit storage requirement into an exact Celsius one. A proposal for this example.
domain: https://the-dock.example/ns#
shapes:
  - https://the-dock.example/ns#FahrenheitStorageRequirementShape
  - https://the-dock.example/ns#CelsiusStorageRequirementShape
process:
  transformer: "Hand-authored for this example"
  transformer_type: human
  inputs:
    - iri: https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md
      role: reference
      description: "DataBook format reference, pinned revision"
---

# Can a Fahrenheit storage requirement become a Celsius one?

The Dock decides whether it can take a crate by comparing the cargo's temperature range with what its storage can hold, and it does that in whole degrees Celsius. A bacon crate arrives with a [storage requirement](storage-requirement-v1.databook.md) of 32–41 °F. A host that finds this profile can see what the conversion takes in, what it gives back and what it keeps. It can then decide whether to run the code in this document.

## What the conversion keeps

The conversion changes the unit and the numbers. It leaves everything else about the requirement as the shipper wrote it.

| Part of the requirement | After conversion |
|---|---|
| `crate`, `cargo` | The same crate IRI and cargo label. |
| `quantity`, `quantityUnit` | The same value and unit. |
| `interval` | The same `fromHour` and `toHour`. |
| `temperatureUnit` | `Celsius` in place of `Fahrenheit`. |
| `lowerBound`, `upperBound` | The exact Celsius equivalents, each as a reduced fraction. |

The Lua function returns every Celsius bound as a numerator and a denominator, reduced to lowest terms. The host builds the output requirement only when both denominators are 1. A bound such as 5/9 °C is not a whole degree. The host reports that result to the shipper and does not round it, because rounding could move a bound into or out of the range a storage unit can hold. This version accepts whole-degree Fahrenheit input only, which the input shape enforces.

## What goes in and what comes out

Two shapes state the contract. The input shape accepts a storage requirement whose unit is Fahrenheit. The output shape accepts one whose unit is Celsius, with whole-degree bounds. Both build on the checks in the storage profile, so the host validates the node against `StorageRequirementShape` as well.

```shacl
<!-- databook:id: input-shape -->
<!-- databook:label: Input: a Fahrenheit storage requirement -->
@prefix dock: <https://the-dock.example/ns#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

dock:FahrenheitStorageRequirementShape a sh:NodeShape ;
    sh:targetClass dock:StorageRequirement ;
    sh:property [ sh:path dock:temperatureUnit ; sh:hasValue dock:Fahrenheit ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:lowerBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:upperBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] .
```

```shacl
<!-- databook:id: output-shape -->
<!-- databook:label: Output: a Celsius storage requirement -->
@prefix dock: <https://the-dock.example/ns#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

dock:CelsiusStorageRequirementShape a sh:NodeShape ;
    sh:targetClass dock:StorageRequirement ;
    sh:property [ sh:path dock:temperatureUnit ; sh:hasValue dock:Celsius ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:lowerBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] ;
    sh:property [ sh:path dock:upperBound ; sh:datatype xsd:integer ; sh:minCount 1 ; sh:maxCount 1 ] .
```

The contract block says which shapes and unit pair a host can match, and what the transformer preserves. A host selects a transformer when the crate requirement conforms to the input shape and the catalog marks one matching version as approved.

```turtle
<!-- databook:id: contract -->
<!-- databook:label: The named transform and what it preserves -->
@prefix build: <https://w3id.org/databook/ns#> .
@prefix dct: <http://purl.org/dc/terms/> .
@prefix dock: <https://the-dock.example/ns#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

<https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0#fahrenheit-to-celsius> a build:NamedTransform ;
    build:transformerType "script" ;
    build:inputType "turtle" ;
    build:outputType "turtle" ;
    dct:title "Convert a Fahrenheit storage requirement to Celsius"@en ;
    dct:created "2026-12-08"^^xsd:date ;
    dock:inputType dock:StorageRequirement ;
    dock:inputShape dock:FahrenheitStorageRequirementShape ;
    dock:outputType dock:StorageRequirement ;
    dock:outputShape dock:CelsiusStorageRequirementShape ;
    dock:fromUnit dock:Fahrenheit ;
    dock:toUnit dock:Celsius ;
    dock:preserves dock:crate, dock:cargo, dock:quantity, dock:quantityUnit, dock:interval ;
    dock:implementation <https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0#convert> .
```

## The conversion

The block takes the Fahrenheit bounds and returns four integers: the lower bound's numerator and denominator, then the upper bound's. It uses only integer arithmetic, so the result is exact. The block is marked `databook:executable: true` with a `lua>=5.4` runtime. The format reference requires explicit confirmation before a host runs such a block. This profile proposes that a host may instead apply a standing policy: run the block only when the profile is the version and digest the host has approved, and give the code no files, network or libraries beyond `string`.

```lua
<!-- databook:id: convert -->
<!-- databook:label: Exact Fahrenheit-to-Celsius conversion -->
<!-- databook:executable: true -->
<!-- databook:runtime: lua>=5.4 -->
return function(low, high)
    local function gcd(a, b)
        if a < 0 then a = -a end
        while b ~= 0 do a, b = b, a % b end
        return a
    end
    local function celsius(f)
        local n, d = (f - 32) * 5, 9
        local g = gcd(n, d)
        return n // g, d // g
    end
    local ln, ld = celsius(low)
    local hn, hd = celsius(high)
    return ln, ld, hn, hd
end
```

## Worked examples

Take the bacon crate's 32–41 °F. The function returns `0, 1, 5, 1`. Both denominators are 1, so the output requirement is 0–5 °C with the same crate, cargo, quantity and 48-hour interval.

Change the lower bound to 33 °F. The function returns `5, 9, 5, 1`. The lower bound is 5/9 °C, between whole degrees, so the host refuses the conversion and sends the question back to the shipper.

```turtle
<!-- databook:id: worked-example -->
<!-- databook:label: The bacon crate's requirement in Celsius -->
@prefix dock: <https://the-dock.example/ns#> .

<https://northfield-provisions.example/crates/bacon-07#requirement> a dock:StorageRequirement ;
    dock:crate <https://northfield-provisions.example/crates/bacon-07> ;
    dock:cargo "bacon" ;
    dock:quantity 400 ;
    dock:quantityUnit dock:Kilogram ;
    dock:temperatureUnit dock:Celsius ;
    dock:lowerBound 0 ;
    dock:upperBound 5 ;
    dock:interval [ dock:fromHour 0 ; dock:toHour 48 ] .
```

## Recover this transformer later

A reader can recover the same transformer from three things: the version IRI in the header, the digest the [catalog](../catalog.databook.md) lists for these exact bytes, and the block name `convert`. The digest of the block itself is the SHA-256 of the lines after the block's `databook:` comment lines and before the closing fence, joined by line feeds, ending with a line feed. A decision receipt that cites the profile version and that block digest lets a second reader fetch the same code and run it on the shipper's declaration. The [catalog guide](../../docs/catalog.md) gives the steps. The transformer's vocabulary and approval status are proposals for this example.
