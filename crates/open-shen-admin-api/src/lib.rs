//! The admin server's gRPC schema, shared by the admin server and the CLI.

pub mod v1 {
    tonic::include_proto!("open_shen.admin.v1");
}
