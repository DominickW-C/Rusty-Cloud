pub use tonic::transport::Server;

use crate::RustyCloud;
pub use tokio::sync::broadcast;
use std::ffi::OsStr;
use std::pin::Pin;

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
        Some(fs_event::Action::LookupEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::GetattrEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::SetattrEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::CreateEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::MkdirEv(req)) => {
            let _ = fs.core_mkdir(fuser::INodeNo(req.ino), OsStr::new(&req.name), None);
        },
        Some(fs_event::Action::RmdirEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::UnlinkEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::RenameEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::ReadEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::ReaddirEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::WriteEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::LinkEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::SymlinkEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::ReadlinkEv(req)) => {
            todo!("finish process_fs_event");
        },
        Some(fs_event::Action::ReleaseEv(req)) => {
            todo!("finish process_fs_event");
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
        gid:fuse_file_attr.gid as u64 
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
            todo!("this")
                /*
                   println!("in server getattr");
                   let inputs = request.get_ref();

                   let response = GetattrRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }

    async fn net_setattr(&self, request: tonic::Request<SetattrReq>)
        -> Result<tonic::Response<SetattrRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server setattr");
                   let inputs = request.get_ref();

                   let response = SetattrRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }
    async fn net_create(&self, request: tonic::Request<CreateReq>)
        -> Result<tonic::Response<CreateRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server create");
                   let inputs = request.get_ref();

                   let response = CreateRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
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
            todo!("this")
                /*
                   println!("in server rmdir");
                   let inputs = request.get_ref();

                   let response = RmdirRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }

    async fn net_unlink(&self, request: tonic::Request<UnlinkReq>)
        -> Result<tonic::Response<UnlinkRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server unlink");
                   let inputs = request.get_ref();

                   let response = UnlinkRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }

    async fn net_rename(&self, request: tonic::Request<RenameReq>)
        -> Result<tonic::Response<RenameRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server rename");
                   let inputs = request.get_ref();

                   let response = RenameRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }

    async fn net_read(&self, request: tonic::Request<ReadReq>)
        -> Result<tonic::Response<ReadRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server read");
                   let inputs = request.get_ref();

                   let response = ReadRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }
    async fn net_readdir(&self, request: tonic::Request<ReaddirReq>)
        -> Result<tonic::Response<ReaddirRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server readdir");
                   let inputs = request.get_ref();

                   let response = ReaddirRes {
                   };

                   Ok(tonic::Response::new(response))
                   */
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
            todo!("this")
                /*
                   println!("in server symlink");
                   let inputs = request.get_ref();

                   let response = SymlinkRes {

                   };

                   Ok(tonic::Response::new(response))
                   */

    }
    async fn net_readlink(&self, request: tonic::Request<ReadlinkReq>)
        -> Result<tonic::Response<ReadlinkRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server readlink");
                   let inputs = request.get_ref();

                   let response = ReadlinkRes {

                   };

                   Ok(tonic::Response::new(response))
                   */

    }
    async fn net_release(&self, request: tonic::Request<ReleaseReq>)
        -> Result<tonic::Response<ReleaseRes>, tonic::Status> {
            todo!("this")
                /*
                   println!("in server release");
                   let inputs = request.get_ref();

                   let response = ReleaseRes {

                   };

                   Ok(tonic::Response::new(response))
                   */
    }
}
