# P10 · Application architecture

[Roadmap](README.md) · Released in Perk 0.9

## Navigation

See [persistent layouts and history](navigation-history.md) for shallow routing, snapshots, restoration, disposal and identity changes. Full-document navigation remains the default.

## Structured sources

The [catalogue](../examples/architecture/src/routes/index.perk) passes nested records, arrays, literals and reactive values through the usual source syntax.

```svelte
<DataSource source={results} load="client"
  args={{ filter: { page, tags: ["books", "maps"] }, per: 25 }} let:data>
  <p>{data.summary}</p>
</DataSource>
```

Use `#[serde(deserialize_with = "perk::structured")]` on the nested Rust field, as in the [resolver](../examples/architecture/src/lib.rs). Each structured field occupies one JSON-encoded query value. Scalars keep their existing form decoding. Rust supplies fixed template arguments and the initial values of reactive ones. Browser changes send the current structured value. Invalid input returns 400. Treat browser-provided values as untrusted. Keep secrets and large payloads out of URLs.

## Routing and deployment

The [platform guide](platform.md) covers colocated Rust handlers, optional service workers, version notifications and verification. The [server tests](../examples/architecture/tests/server.rs) exercise method dispatch, 404 fallback, action collisions and typed queries. The [browser checks](../examples/architecture/tests/deployment.cjs) exercise the compiled binaries and inspect the offline cache.
