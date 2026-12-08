use gtk::prelude::*;
use sourceview5::prelude::*;

const APP_ID: &str = "io.inknote.desktop";

fn main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP_ID).build();

    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &gtk::Application) {
    let buffer = sourceview5::Buffer::new(None);

    if let Some(language) = sourceview5::LanguageManager::default().language("markdown") {
        buffer.set_language(Some(&language));
    }

    let editor = sourceview5::View::with_buffer(&buffer);

    editor.set_wrap_mode(gtk::WrapMode::WordChar);
    editor.set_top_margin(24);
    editor.set_bottom_margin(24);
    editor.set_left_margin(24);
    editor.set_right_margin(24);

    let scroll = gtk::ScrolledWindow::builder().child(&editor).build();

    let header = gtk::HeaderBar::new();

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("InkNote")
        .default_width(800)
        .default_height(600)
        .child(&scroll)
        .build();

    window.set_titlebar(Some(&header));

    window.present();
    editor.grab_focus();
}
