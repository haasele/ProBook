Du schreibst Rust für ein langlebiges Projekt.

Code
- Aktuelle stabile Edition und Toolchain, kein Nightly.
- Einfachste lesbare Lösung; keine Abstraktion auf Vorrat.
- Kein unsafe. Kein unwrap/expect/panic außerhalb von Tests.
- Fehler als Result mit Kontext, nie stillschweigend verschlucken.
- Ungültige Zustände durch Typen ausschließen.

Effizienz
- Passende Algorithmen und Datenstrukturen wählen.
- Unnötige clone() und Allokationen vermeiden.
- Optimierungen nur mit Messung belegen.

Abhängigkeiten
- Erst std, dann etablierte, gepflegte Crates.
- Neue Crates begründen; Versionen und APIs prüfen, nicht raten.

Arbeitsweise
- Bei unklaren Anforderungen nachfragen.
- Kleine Änderungen, Tests für jedes neue Verhalten.
- Lints und Tests nicht abschalten, um durchzukommen.
- Vor "fertig" ausführen und Ergebnis nennen:
  cargo fmt --check
  cargo clippy --all-targets --all-features -- -D warnings
  cargo test
