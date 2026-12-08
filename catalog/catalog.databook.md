---
id: https://the-dock.example/catalog
title: "Which profiles can a dock adopt?"
type: databook
version: 1.0.0
created: 2026-12-08
description: >
  A list of versioned profile DataBooks a dock can adopt, each with a digest.
  A proposal for this example.
domain: https://the-dock.example/ns#
process:
  transformer: "Hand-authored for this example"
  transformer_type: human
  inputs:
    - iri: https://github.com/kurtcagle/databook/blob/27d014a5e69c3ccbde0a59fb5efc1feea86e7478/SPEC.md
      role: reference
      description: "DataBook format reference, pinned revision"
---

# Which profiles can a dock adopt?

A dock that receives a crate declaration it has not seen before needs two things. It needs to know how to read the declaration, and it needs a way to turn it into the terms the dock works in. This catalog lists the profiles a dock can use for that. Each entry links to a versioned [profile DataBook](profiles/storage-requirement-v1.databook.md) that a person can read and a host can check.

The catalog finds a profile a host can adopt. It does not decide whether a host should accept a crate, and it does not grant anyone authority to act. The IRI of a catalog is its address. The dock that fetches it chooses which entries to trust.

## Entries

| Profile | Kind | What it does |
|---|---|---|
| [Storage requirement 1.0.0](profiles/storage-requirement-v1.databook.md) | Storage requirement | Says how a crate states its cargo, quantity, temperature range and interval. |
| [Fahrenheit to Celsius 1.0.0](profiles/temperature-fahrenheit-to-celsius-v1.databook.md) | Transformer | Converts a Fahrenheit storage requirement into a Celsius one, exactly, with the crate, cargo, quantity and interval unchanged. |

Each entry records the profile's version and the SHA-256 digest of its DataBook bytes. A host that fetches a profile checks the digest before it reads the profile or runs any code in it. The transformer entry is marked approved, which means this catalog has chosen to publish it for use. A host that applies its own policy may still decline it.

```turtle
<!-- databook:id: entries -->
<!-- databook:label: Catalog entries -->
@prefix dock: <https://the-dock.example/ns#> .

<https://the-dock.example/catalog> a dock:Catalog ;
    dock:entry <https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> ,
               <https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0> .

<https://the-dock.example/catalog/profiles/storage-requirement/1.0.0> a dock:Profile , dock:StorageRequirementProfile ;
    dock:name "storage-requirement" ;
    dock:version "1.0.0" ;
    dock:digest "sha256:9ba02f61bc951f06c5a5df3a1f3cff00675c0d32162037e56a8f1d11fda6d51f" .

<https://the-dock.example/catalog/profiles/temperature-fahrenheit-to-celsius/1.0.0> a dock:Profile , dock:TransformerProfile ;
    dock:name "temperature-fahrenheit-to-celsius" ;
    dock:version "1.0.0" ;
    dock:digest "sha256:c924d0084c2f5ce2a444f1b203810a07e49171aaa5865fb0b96e7f5c87b03efa" ;
    dock:approval dock:Approved .
```

The vocabulary and entries are proposals for this example. [Catalog guide](../docs/catalog.md)
