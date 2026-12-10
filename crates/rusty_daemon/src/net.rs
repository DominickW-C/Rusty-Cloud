pub use tonic::transport::Server;

use crate::RustyCloud;
pub use tokio::sync::broadcast;
use std::ffi::OsStr;
use std::pin::Pin;
use std::path::Path;

use crate::datatypes::rusty_net::*;

pub use crate::datatypes::rusty_net::rusty_net_proto_client::RustyNetProtoClient;
pub use crate::datatypes::rusty_net::rusty_net_proto_server::{ 
    RustyNetProto, 
    RustyNetProtoServer,
};

pub use tokio_stream::{
    wrappers::BroadcastStream,
    Stream, 
    StreamExt
};

use tonic::Status;

use std::sync::atomic::Ordering;

pub fn process_fs_event (fs: &RustyCloud, event: FsEvent) {

    if *fs.client_id.as_deref().unwrap() == event.origin_client_id {
        return
    }
    
    match event.action {
        Some(fs_event::Action::AssignedClientId(..)) => {
            panic!("this should never be called");
        }
        Some(fs_event::Action::SetattrEv(req)) => {
            let _ = fs.core_setattr(fuser::INodeNo(req.ino), Some(req.size), None);
        },
        Some(fs_event::Action::CreateEv(req)) => {
            let _ = fs.core_create(fuser::INodeNo(req.ino), OsStr::new(&req.name), None);
        },
        Some(fs_event::Action::MkdirEv(req)) => {
            let _ = fs.core_mkdir(fuser::INodeNo(req.ino), OsStr::new(&req.name), None);
        },
        Some(fs_event::Action::RmdirEv(req)) => {
            fs.core_rmdir(fuser::INodeNo(req.ino), OsStr::new(&req.name), None);
        },
        Some(fs_event::Action::UnlinkEv(req)) => {
            fs.core_unlink(fuser::INodeNo(req.ino), OsStr::new(&req.name), None);
        },
        Some(fs_event::Action::RenameEv(req)) => {
            let _ = fs.core_rename(fuser::INodeNo(req.ino), OsStr::new(&req.name), fuser::INodeNo(req.new_ino), OsStr::new(&req.new_name), None);
        },
        Some(fs_event::Action::WriteEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::LinkEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::SymlinkEv(req)) => {
            let _ = fs.core_symlink(fuser::INodeNo(req.ino), OsStr::new(&req.name), Path::new(&req.target), None);
        },
        None => {
            println!("ERROR ENCOUNTERED");
        }
    }

}

fn convert_fuse_attr(fuse_file_attr: fuser::FileAttr) -> FileAttr {
    FileAttr {
        ino: fuse_file_attr.ino.0,
        perm: fuse_file_attr.perm as u64,
        size: fuse_file_attr.size,
        blocks: fuse_file_attr.blocks,
        uid: fuse_file_attr.uid as u64,
        gid: fuse_file_attr.gid as u64,
        nlink: fuse_file_attr.nlink as u64,
        kind: match fuse_file_attr.kind {
            fuser::FileType::RegularFile => FileType::RegularFile.into(),
            fuser::FileType::Directory => FileType::Directory.into(),
            fuser::FileType::Symlink => FileType::Symlink.into(),
            _ => {
                panic!("should not be possible")
            },

        } 

    }
}

#[derive(Debug)]
pub struct RustyNetProtoService {
    pub fs: RustyCloud,
    pub tx: broadcast::Sender<FsEvent>
}

#[tonic::async_trait]
impl RustyNetProto for RustyNetProtoService {

    /*
     * The function is called when the client makes a subscribe request. the client is already
     * connected to the server and can send messages back and forth, although this opens up a
     * constant stream. it will subscribe, and then create the broadcast stream. the || represents
     * an anonymous functions, a filer_map will iterate and translate the data stream it receives.
     * Box and pin are to do heap allocation and force it to stay in a certain place in memory. Send
     * is saying that ownership can be transferred across multiple threads safely (+ is like an "and"
     * and not adding things together). the server creates (subscribes) an object which is what will
     * communicate data over to a client. this is only for sending data to a client
     */
    type SubscribeStream = Pin<Box<dyn Stream<Item = Result<FsEvent, tonic::Status>> + Send>>;
    async fn subscribe(&self, _request: tonic::Request<SubscribeReq>)
        -> Result<tonic::Response<Self::SubscribeStream>, tonic::Status> {
            
        let assigned_id = self.fs.next_client_id.as_ref().unwrap().fetch_add(1, Ordering::Relaxed);

        //send over an id before we start subscibe to the server
        let id_stream: tokio_stream::Once<Result<FsEvent, Status>> = tokio_stream::once(Ok(FsEvent {
            action: Some(fs_event::Action::AssignedClientId(assigned_id)),
            origin_client_id: 0
        }));

        let rx = self.tx.subscribe();

        let stream = BroadcastStream::new(rx).filter_map(|result| match result {
            Ok(event) => Some(Ok(event)),
            Err(_) => {
                println!("error when subscribing");
                None
            }
        });

        //makes sure that the first thing that a client gets is its id
        let combined_stream = id_stream.chain(stream); 

        Ok(tonic::Response::new(Box::pin(combined_stream)))
    }

    async fn net_setattr(&self, request: tonic::Request<SetattrReq>)
        -> Result<tonic::Response<SetattrRes>, tonic::Status> {
            println!("in server setattr");
            let inputs = request.get_ref();

            let fuse_file_attr = self.fs.core_setattr(fuser::INodeNo(inputs.ino), Some(inputs.size), None).unwrap();

            let proto_file_attr = convert_fuse_attr(fuse_file_attr);

            let response = SetattrRes {
                found: true,
                attr: Some(proto_file_attr)
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::SetattrEv(*inputs)),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))


    }
    async fn net_create(&self, request: tonic::Request<CreateReq>)
        -> Result<tonic::Response<CreateRes>, tonic::Status> {
            println!("in server create");
            let inputs = request.get_ref();

            let fuse_file_attr = self.fs.core_create(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), None).unwrap().file_attr;

            let proto_file_attr = convert_fuse_attr(fuse_file_attr);

            let response = CreateRes {
                found: true,
                attr: Some(proto_file_attr)
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::CreateEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))

    }

    async fn net_mkdir(&self, request: tonic::Request<MkdirReq>)
        -> Result<tonic::Response<MkdirRes>, tonic::Status> {
            println!("in server mkdir");
            let inputs = request.get_ref();

            let fuse_file_attr = self.fs.core_mkdir(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), None).unwrap();

            let proto_file_attr = convert_fuse_attr(fuse_file_attr);

            let response = MkdirRes {
                found: true,
                attr: Some(proto_file_attr)
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::MkdirEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
    }

    async fn net_rmdir(&self, request: tonic::Request<RmdirReq>)
        -> Result<tonic::Response<RmdirRes>, tonic::Status> {
            println!("in server rmdir");
            let inputs = request.get_ref();

            self.fs.core_rmdir(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), None);

            let response = RmdirRes {
                found: true,
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::RmdirEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
    }

    async fn net_unlink(&self, request: tonic::Request<UnlinkReq>)
        -> Result<tonic::Response<UnlinkRes>, tonic::Status> {
            println!("in server unlink");
            let inputs = request.get_ref();

            self.fs.core_unlink(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), None);

            let response = UnlinkRes {
                found: true,
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::UnlinkEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
    }

    async fn net_rename(&self, request: tonic::Request<RenameReq>)
        -> Result<tonic::Response<RenameRes>, tonic::Status> {
            println!("in server unlink");
            let inputs = request.get_ref();

            self.fs.core_rename(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), fuser::INodeNo(inputs.new_ino), OsStr::new(&inputs.new_name), None);

            let response = RenameRes {
                found: true,
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::RenameEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))

    }

    async fn net_write(&self, request: tonic::Request<WriteReq>)
        -> Result<tonic::Response<WriteRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server write");
                   let inputs = request.get_ref();

                   let response = WriteRes {

                   };

                   Ok(tonic::Response::new(response))
                   */

    }

    async fn net_link(&self, request: tonic::Request<LinkReq>)
        -> Result<tonic::Response<LinkRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server link");
                   let inputs = request.get_ref();

                   let response = LinkRes {

                   };

                   Ok(tonic::Response::new(response))
                   */

    }
    async fn net_symlink(&self, request: tonic::Request<SymlinkReq>)
        -> Result<tonic::Response<SymlinkRes>, tonic::Status> {
            println!("in server unlink");
            let inputs = request.get_ref();

            let symlink_attr = self.fs.core_symlink(fuser::INodeNo(inputs.ino), OsStr::new(&inputs.name), Path::new(&inputs.target), None).unwrap();

            let proto_file_attr = convert_fuse_attr(symlink_attr); 

            let response = SymlinkRes {
                found: true,
                attr: Some(proto_file_attr) 
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::SymlinkEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
    }
}
