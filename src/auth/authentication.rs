use smb2::{ClientConfig, SmbClient, Tree};

pub const SERVER: &str = "192.168.1.1";
pub const SHARE: &str = "usb-0781-3d009e_1";

pub async fn connect_share(username: &str, password: &str) -> smb2::Result<(SmbClient, Tree)> {
    let mut client = SmbClient::connect(ClientConfig {
        addr: format!("{SERVER}:445"),
        username: username.to_owned(),
        password: password.to_owned(),
        domain: "WORKGROUP".into(),
        ..Default::default()
    })
    .await?;
    let tree = client.connect_share(SHARE).await?;
    Ok((client, tree))
}
