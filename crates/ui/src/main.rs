//! Binário da interface sozinha: modo `--quadro` e modo livre com o núcleo fake.
//! O app de verdade (`app/eavely`) chama `eavely_ui::rodar(ponte, caixas)`.
fn main() {
    eavely_ui::app::fake();
}
