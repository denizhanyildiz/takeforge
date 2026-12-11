# Tauri 2 shell with a Rust core

Status: Accepted (2026-12-11)

## Context
A desktop shell must run on macOS and Windows with minimal idle RAM. Electron bundles Chromium + Node (~200 MB+ idle). Tauri uses the system WebView (WebKit / WebView2) and a Rust backend.

## Decision
Use Tauri 2. All network, MCP, storage and orchestration live in Rust crates; the WebView only renders.

## Consequences
Small installer, low idle RAM, one async runtime. Cost: WebView differences between platforms must be tested on both.
