#[path = "build_markdown.rs"]
mod build_markdown;

fn main() {
    perk_compiler::Build::new().render_markdown(build_markdown::render).run();
}
