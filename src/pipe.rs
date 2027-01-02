use std::{io, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    time::{sleep, timeout},
};

pub const VRCHAT: &str = r"\\.\pipe\VRChatURLLaunchPipe";
const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
const SECURITY_ANONYMOUS: u32 = SECURITY_SQOS_PRESENT;

pub async fn write(name: &str, link: &str, limit: Duration) -> io::Result<()> {
    write_checked(name, link, limit, |_| Ok(())).await
}

pub async fn write_checked(
    name: &str,
    link: &str,
    limit: Duration,
    check: impl Fn(&NamedPipeClient) -> io::Result<()>,
) -> io::Result<()> {
    timeout(limit, async {
        let mut pipe = loop {
            let mut options = ClientOptions::new();
            options.security_qos_flags(SECURITY_ANONYMOUS);
            match options.open(name) {
                Ok(pipe) => break pipe,
                Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(231) => {
                    sleep(Duration::from_millis(50)).await
                }
                Err(e) => return Err(e),
            }
        };
        check(&pipe)?;
        pipe.write_all(link.as_bytes()).await?;
        pipe.flush().await?;
        if pipe.read_u8().await? != 1 {
            return Err(io::Error::other("VRChat declined the launch link."));
        }
        Ok(())
    })
    .await?
}
