//! Opens the Windows "Default apps" settings page.

use std::io;

pub fn open() -> io::Result<()> {
    crate::shell::open("ms-settings:defaultapps")
}
