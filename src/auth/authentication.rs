use smb2::{ClientConfig, SmbClient, Tree};

pub const SERVER: &str = "192.168.1.1";
pub const SHARE: &str = "usb-0781-3d009e_1";
pub const DOMAIN: &str = "WORKGROUP";

pub async fn connect_share_to(
    server: &str,
    share: &str,
    domain: &str,
    username: &str,
    password: &str,
) -> smb2::Result<(SmbClient, Tree)> {
    let addr = if server.contains(':') {
        server.to_owned()
    } else {
        format!("{server}:445")
    };
    let mut client = SmbClient::connect(ClientConfig {
        addr,
        username: username.to_owned(),
        password: password.to_owned(),
        domain: domain.to_owned(),
        ..Default::default()
    })
    .await?;
    let tree = client.connect_share(share).await?;
    Ok((client, tree))
}

#[allow(dead_code)]
pub async fn connect_share(username: &str, password: &str) -> smb2::Result<(SmbClient, Tree)> {
    connect_share_to(SERVER, SHARE, DOMAIN, username, password).await
}
