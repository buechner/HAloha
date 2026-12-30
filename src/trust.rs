//! The certificates that Android trusts. Only Java programs can ask it to check one,
//! but the files are there for everyone.

use rustls::crypto::aws_lc_rs;
use rustls::pki_types::CertificateDer;
use rustls::{ClientConfig, RootCertStore};
use std::path::Path;
use std::sync::{Arc, LazyLock};

/// Those of newer and older systems, and those that the user has added.
const FOLDERS: [&str; 3] = ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts", "/data/misc/user/0/cacerts-added"];

pub fn certificates() -> Vec<CertificateDer<'static>> {
    let mut all = vec![];
    for folder in FOLDERS.map(Path::new).into_iter().filter(|f| f.is_dir()) {
        all.extend(rustls_native_certs::load_certs_from_paths(None, Some(folder)).certs);
    }
    all.sort_by(|a, b| a.as_ref().cmp(b.as_ref()));
    all.dedup();
    all
}

pub fn client() -> Arc<ClientConfig> {
    static CLIENT: LazyLock<Arc<ClientConfig>> = LazyLock::new(|| {
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(certificates());
        let config = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()
            .expect("the usual versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Arc::new(config)
    });
    CLIENT.clone()
}
