# Clean-Room Policy

Status: active baseline

FFinder is an independent project. It can implement common file-search concepts, but it must not copy proprietary assets, private formats, private protocols, or product identity from other tools.

## Allowed

- Use public Microsoft documentation and documented Windows APIs.
- Use public Rust crate documentation.
- Study public feature categories at a high level.
- Create original query examples, docs, icons, UI, settings, data formats, and protocols.
- Record source-derived facts separately from engineering inferences.

## Not Allowed

- Copy product names, icons, screenshots, UI assets, installer text, website copy, or documentation wording from other tools.
- Reverse engineer private database formats or IPC protocols.
- Claim drop-in compatibility with proprietary internals.
- Accept contributions based on reverse-engineered private behavior.
- Publish UI that is visually confusable with another product.

## Contributor Requirement

Contributors must disclose if a proposed change is derived from reverse engineering, private protocols, copied docs, or proprietary assets. Such contributions must be rejected unless legal review explicitly approves them.

## Documentation Rule

All FFinder examples must be original. Do not copy query examples wholesale from another product's documentation.

