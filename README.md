# NexiWord by Nexiquar

NexiWord è il word processor Nexiquar: documenti .docx/.odt/.rtf/.html/.md/.tex/.txt, ribbon, stili, tabelle, revisione, riferimenti, stampa unione e PDF. Gira su Linux, Windows, macOS e web (WebAssembly).

- Sito Nexiquar: https://nexiquar.netlify.app/
- Codice NexiWord: https://github.com/Informatibotweb/NexiWord

## Build Linux
```sh
cargo build --release -p wordcraft -p wordcraft-cli
./target/release/nexiword --sample
./target/release/nexiword-cli --help
```
(I nomi interni dei crate Rust restano quelli upstream per compatibilità; binari, UI, icona e pacchetti sono NexiWord.)

## Licenza e attribuzione
Fork di WordCraft (storytold/wordcraft), usato sotto licenza MIT OR Apache-2.0. Copyright e attribuzioni originali sono mantenuti in `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` e `ATTRIBUTION.md`; le modifiche di rebranding sono di Nexiquar. Nessun link ArtCraft/WordCraft resta nella UI: i riferimenti upstream compaiono solo nelle attribuzioni legali.

## NexiOffice

**NexiOffice** è la suite ufficio di **Nexiquar**: quattro app libere e open source.

| App | A cosa serve | Download |
|---|---|---|
| **NexiWord** | Documenti e testi | [GitHub](https://github.com/Informatibotweb/NexiWord/releases/latest) |
| **NexiDeck** | Presentazioni e slide | [GitHub](https://github.com/Informatibotweb/NexiDeck/releases/latest) |
| **NexiGrid** | Fogli di calcolo | [GitHub](https://github.com/Informatibotweb/NexiGrid/releases/latest) |
| **NexiPDF** | Leggere, organizzare e proteggere PDF | [GitHub](https://github.com/Informatibotweb/NexiPDF/releases/latest) |

Documenti cloud e invio a Quar AI: [NexiOffice su NexiCloud](https://nexicloud.netlify.app/nexioffice.html).
