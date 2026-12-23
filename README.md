# Glitch Samba

Glitch Samba is a desktop SMB file manager built with Rust and egui. It connects to an SMB2/SMB3 share and provides a graphical browser for working with files on the share.

## Requirements

- Rust and Cargo (edition 2024)
- A desktop environment capable of running native egui apps
- Network access to an SMB server on TCP port 445
- A valid SMB username and password with permission to access the share

## Run

From the project directory:

```sh
cargo run
```

The sign-in screen defaults to:

| Setting | Default |
| --- | --- |
| Server | `192.168.1.1` |
| Port | `445` |
| Share | `usb-0781-3d009e_1` |
| Domain | `WORKGROUP` |

Use the connection settings on the sign-in screen to change the server, share, or domain. Enter your SMB username and password to connect. Credentials are kept in memory for the current app session and are not stored in the project.

## Features

- Browse folders and view file names, sizes, and modification times
- Create files and folders, rename items, and delete files or empty folders
- Upload local files or folders, including by dragging them into the app
- Download files to the computer
- View and edit UTF-8 text files
- Preview PDFs and common image formats: PNG, JPEG, GIF, BMP, TIFF, and WebP
- See share storage usage and folder analytics
- Queue transfers, view progress, cancel transfers, and retry them; retries resume partial transfers where possible
- Keep the authenticated SMB session open between operations to reduce repeated connection setup

PDF previews render up to the first 20 pages. Image previews are limited to 4096 × 4096 pixels and scaled down for display. Files larger than 64 MiB are not previewed, but can still be downloaded.

## Notes

- SMB permissions on the server determine which operations are available.
- Deleting a file or an empty folder changes the remote share and cannot be undone from the app.
- Uploads do not overwrite existing remote files. If a transfer is cancelled or fails, its partial data is retained for retry.

## Development

Check that the project compiles with:

```sh
cargo check
```

Format Rust code with:

```sh
cargo fmt
```
