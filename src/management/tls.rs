//! TLS for the management server (`management-server-tls-enabled`): the certificate and key
//! come from a PKCS12 keystore, as in vanilla's `JsonRpcSslContextProvider`.

use std::sync::Arc;

/// Vanilla reads the password from this environment variable first.
const PASSWORD_ENV: &str = "MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD";

pub fn acceptor(path: &str, password: &str) -> Result<tokio_rustls::TlsAcceptor, String> {
    if path.is_empty() {
        return Err("TLS is enabled but keystore is not configured".into());
    }
    let file = std::path::Path::new(path);
    if !file.is_file() {
        return Err(format!("Supplied keystore is not a file or does not exist: '{path}'"));
    }
    let password = std::env::var(PASSWORD_ENV).unwrap_or_else(|_| password.to_string());
    let der = std::fs::read(file).map_err(|e| e.to_string())?;
    let (certs, key) = super::pkcs12::read(&der, &password)?;
    #[allow(deprecated)] // ring has no post-quantum key exchange, as for the NetherNet signaling server
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| e.to_string())?;
    Ok(tokio_rustls::TlsAcceptor::from(Arc::new(config)))
}

/// `JsonRpcSslContextProvider.printInstructions`.
pub fn print_instructions() {
    log::info!("To use TLS for the management server, please follow these steps:");
    log::info!("1. Set the server property 'management-server-tls-enabled' to 'true' to enable TLS");
    log::info!("2. Create a keystore file of type PKCS12 containing your server certificate and private key");
    log::info!("3. Set the server property 'management-server-tls-keystore' to the path of your keystore file");
    log::info!(
        "4. Set the keystore password via the environment variable 'MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD', or system property 'management.tls.keystore.password', or server property 'management-server-tls-keystore-password'"
    );
    log::info!("5. Restart the server to apply the changes.");
}
