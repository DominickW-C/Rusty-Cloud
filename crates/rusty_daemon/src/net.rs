pub use tonic::transport::Server;
pub mod rusty_net {
    tonic::include_proto!("rusty_net");
}
use rusty_net::*;

use crate::RustyCloud;
pub use tokio::sync::broadcast;
use std::ffi::OsStr;

pub use rusty_net::rusty_net_proto_server::{ RustyNetProto, RustyNetProtoServer };

fn convert_fuse_attr(fuse_file_attr: fuser::FileAttr) -> FileAttr {

    let proto_file_attr = FileAttr {
        ino: fuse_file_attr.ino.0,
        perm: fuse_file_attr.perm as u64,
        size: fuse_file_attr.size,
        blocks: fuse_file_attr.blocks,
        uid: fuse_file_attr.uid as u64,
        gid:fuse_file_attr.gid as u64 
    };

    proto_file_attr
}

#[derive(Debug)]
pub struct RustyNetProtoService {
    pub fs: RustyCloud,
    pub tx: broadcast::Sender<FsEvent>
}

#[tonic::async_trait]
impl RustyNetProto for RustyNetProtoService {

    async fn net_lookup(&self, _request: tonic::Request<LookupReq>) 
        -> Result<tonic::Response<LookupRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server lookup");
                   let inputs = request.get_ref();
                   let respone = LookupRes {
                   };

                   Ok(tonic::Response::new(respone))
                   */
    } 

    async fn net_getattr(&self, request: tonic::Request<GetattrReq>)
        -> Result<tonic::Response<GetattrRes>, tonic::Status> {
            println!("in server getattr");
            let inputs = request.get_ref();

            let response = GetattrRes {

            };

            Ok(tonic::Response::new(response))
    }

    async fn net_setattr(&self, request: tonic::Request<SetattrReq>)
        -> Result<tonic::Response<SetattrRes>, tonic::Status> {
            println!("in server setattr");
            let inputs = request.get_ref();

            let response = SetattrRes {

            };

            Ok(tonic::Response::new(response))
    }
    async fn net_create(&self, request: tonic::Request<CreateReq>)
        -> Result<tonic::Response<CreateRes>, tonic::Status> {
            println!("in server create");
            let inputs = request.get_ref();

            let response = CreateRes {

            };

            Ok(tonic::Response::new(response))
    }

    async fn net_mkdir(&self, request: tonic::Request<MkdirReq>)
        -> Result<tonic::Response<MkdirRes>, tonic::Status> {
            println!("in server mkdir");
            let inputs = request.get_ref();

            let fuse_file_attr = self.fs.core_mkdir(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name)).unwrap();

            let proto_file_attr = convert_fuse_attr(fuse_file_attr);

            let response = MkdirRes {
                found: true,
                attr: Some(proto_file_attr)
            };

            self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::MkdirEv(inputs.clone())) 
            });

            Ok(tonic::Response::new(response))
    }

    async fn net_rmdir(&self, request: tonic::Request<RmdirReq>)
        -> Result<tonic::Response<RmdirRes>, tonic::Status> {
            println!("in server rmdir");
            let inputs = request.get_ref();

            let response = RmdirRes {

            };

            Ok(tonic::Response::new(response))
    }

    async fn net_unlink(&self, request: tonic::Request<UnlinkReq>)
        -> Result<tonic::Response<UnlinkRes>, tonic::Status> {
            println!("in server unlink");
            let inputs = request.get_ref();

            let response = UnlinkRes {

            };

            Ok(tonic::Response::new(response))
    }

    async fn net_rename(&self, request: tonic::Request<RenameReq>)
        -> Result<tonic::Response<RenameRes>, tonic::Status> {
            println!("in server rename");
            let inputs = request.get_ref();

            let response = RenameRes {

            };

            Ok(tonic::Response::new(response))
    }

    async fn net_read(&self, request: tonic::Request<ReadReq>)
        -> Result<tonic::Response<ReadRes>, tonic::Status> {
            println!("in server read");
            let inputs = request.get_ref();

            let response = ReadRes {

            };

            Ok(tonic::Response::new(response))
    }
    async fn net_readdir(&self, request: tonic::Request<ReaddirReq>)
        -> Result<tonic::Response<ReaddirRes>, tonic::Status> {
            println!("in server readdir");
            let inputs = request.get_ref();

            let response = ReaddirRes {
            };

            Ok(tonic::Response::new(response))
    }

    async fn net_write(&self, request: tonic::Request<WriteReq>)
        -> Result<tonic::Response<WriteRes>, tonic::Status> {
            println!("in server write");
            let inputs = request.get_ref();

            let response = WriteRes {

            };

            Ok(tonic::Response::new(response))

    }

    async fn net_link(&self, request: tonic::Request<LinkReq>)
        -> Result<tonic::Response<LinkRes>, tonic::Status> {
            println!("in server link");
            let inputs = request.get_ref();

            let response = LinkRes {

            };

            Ok(tonic::Response::new(response))

    }
    async fn net_symlink(&self, request: tonic::Request<SymlinkReq>)
        -> Result<tonic::Response<SymlinkRes>, tonic::Status> {
            println!("in server symlink");
            let inputs = request.get_ref();

            let response = SymlinkRes {

            };

            Ok(tonic::Response::new(response))

    }
    async fn net_readlink(&self, request: tonic::Request<ReadlinkReq>)
        -> Result<tonic::Response<ReadlinkRes>, tonic::Status> {
            println!("in server readlink");
            let inputs = request.get_ref();

            let response = ReadlinkRes {

            };

            Ok(tonic::Response::new(response))

    }
    async fn net_release(&self, request: tonic::Request<ReleaseReq>)
        -> Result<tonic::Response<ReleaseRes>, tonic::Status> {
            println!("in server release");
            let inputs = request.get_ref();

            let response = ReleaseRes {

            };

            Ok(tonic::Response::new(response))
    }
}
