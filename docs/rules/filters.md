# Rules: filters and away message

Binding for every change here. Short form of what was decided; why and how is in [filters-and-upstream.md](../history/filters-and-upstream.md). Replace what is outdated instead of adding.

## Filters and away message

- Rules are Bulwark's JSON and the script is Bulwark's Sieve byte for byte (`core/src/filters/bulwark/`, `core/src/ffi/filter_rules.rs`). The app parses no Sieve except the `require` list. The old M8 calls are for the CLI only.
- Never write over a script the app cannot read as rules (opaque or foreign), nor one edited by hand without asking. Exception: a script of only `require` and the server's rules region is taken over as "no rules" with the region kept verbatim. Keep the external section, unknown keys and the server's region. A write needs a read in the same run.
- Never touch `vacation` or Stalwart 1.2's `managed`: they are the server's away message scripts, never written and never taken as the filters. The include names the one the server uses; one of `managed` stays when the away message is off.
- The UI never says "Bulwark"; credit stays in `RuleModel.kt`, About and the documentation.

## When Bulwark changes its generator

- The app writes the newest form and still reads whole scripts in the older ones it knows (`generate.rs`, `Form`). Whoever changes the generator adds the old form there.
- `externalRulesChecked` is set after the external section was looked through once for copies Bulwark 1.26.1 left behind. An old copy followed by `else` or `elsif` is never removed.
