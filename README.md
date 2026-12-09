<div align="center">

<img src="assets/inknote.png" width="128" alt="InkNote">

# InkNote

**Write. Draw. Organize.**

A lightweight, native handwritten Markdown notebook for Linux.

Built with Rust, GTK4 and Cairo.

</div>

## Features

- Native Linux application
- Markdown editing with live formatting
- Freehand drawing and highlighting
- Touchscreen and stylus support
- Two-finger scrolling
- Handwriting selection, movement and resizing
- Unified undo and redo
- Interactive checklists
- Graphical tables
- Syntax-highlighted code blocks
- Notebook and folder organization
- In-note search
- Automatic saving and recovery
- Workspace restoration
- Markdown and PDF export
- Offline operation

## Performance

InkNote is designed to run on modest hardware without
requiring Electron or a web browser.

Development benchmarks on an Intel N95 device:

- Approximately 108 MiB proportional memory usage
  with the Cairo renderer
- Approximately 4.1 MB optimized executable
- No swap usage during the benchmark

Actual performance depends on hardware and document size.

## Installation

The official Arch Linux package will be available
through GitHub Releases.

## Build from source

On Arch Linux:

    sudo pacman -S --needed base-devel rust gtk4 gtksourceview5 cairo pango

    git clone https://github.com/karlmh404/inknote.git
    cd inknote
    cargo build --release --locked
    ./target/release/inknote

## Build an Arch Linux package

    ./packaging/build-package.sh

The generated package will be available in the dist directory.

## File format

InkNote stores notes as Markdown files with companion
files for handwritten content.

## Known limitations

- PDF pagination may leave additional whitespace to
  preserve tables, code blocks and handwritten content.
- Arabic text renders visually in exported PDFs, but
  copying Arabic text from a PDF may produce incorrect characters.

## Author

Developed by Karl Mehanna.

