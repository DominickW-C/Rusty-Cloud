pub use tonic::transport::Server;

use crate::RustyCloud;
pub use tokio::sync::broadcast;
use std::ffi::OsStr;
use std::pin::Pin;
use std::path::Path;
use std::collections::HashMap;

use crate::datatypes::rusty_net::*;
use crate::datatypes::NodeKind;
use crate::datatypes::GroupType;
use std::time::UNIX_EPOCH;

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
            let _ = fs.core_write(fuser::INodeNo(req.ino), &req.data, None);
        },
        Some(fs_event::Action::LinkEv(req)) => {
            let _ = fs.core_link(fuser::INodeNo(req.ino), fuser::INodeNo(req.new_ino), OsStr::new(&req.name), None).unwrap();
        },
        Some(fs_event::Action::SymlinkEv(req)) => {
            let _ = fs.core_symlink(fuser::INodeNo(req.ino), OsStr::new(&req.name), Path::new(&req.target), None);
        },
        None => {
            println!("ERROR ENCOUNTERED");
        }
    }

}

pub fn convert_proto_attr(proto_file_attr: FileAttr) -> fuser::FileAttr {
    fuser::FileAttr {
        ino: fuser::INodeNo(proto_file_attr.ino),
        perm: proto_file_attr.perm as u16,
        size: proto_file_attr.size,
        blocks: proto_file_attr.blocks,
        uid: proto_file_attr.uid as u32,
        gid: proto_file_attr.gid as u32,
        nlink: proto_file_attr.nlink as u32,
        atime: UNIX_EPOCH,
        mtime: UNIX_EPOCH,
        ctime: UNIX_EPOCH,
        crtime: UNIX_EPOCH,
        blksize: 4096,
        flags: 0,
        rdev: 0,
        kind: match proto_file_attr.kind() {
            FileType::RegularFile => fuser::FileType::RegularFile,
            FileType::Directory => fuser::FileType::Directory,
            FileType::Symlink => fuser::FileType::Symlink,
            FileType::Unknown => panic!("should not happen"),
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

    async fn sync_client(&self, _request: tonic::Request<SubscribeReq>) -> Result<tonic::Response<RustyCloudSnapshot>, tonic::Status> {
        println!("in server sync_client");

        //1. copy the data from the servers fs into variables

        let mut snap_node_map: HashMap<u64, FileNode> = HashMap::new();

        let f_node = self.fs.f_node.lock().unwrap().clone();
        for (key, value) in f_node {

            let proto_file_attr = convert_fuse_attr(value.attr);

            let proto_file_type = match value.file_type {
                NodeKind::File { file_data } => {
                    Some(file_node::FileType::NodeKindFile(NkFile {
                        file_data
                    }))
                },
                NodeKind::Directory { children } => {
                    Some(file_node::FileType::NodeKindDirectory(NkDir {
                        children
                    }))
                },
                NodeKind::Symlink { target_ino } => {
                    Some(file_node::FileType::NodeKindSymlink(NkSym {
                        target_ino
                    }))
                }
            };

            let hash = match value.hash {
                Some(ha) => ha.to_vec(),
                None => Vec::new()
            }; 

            let proto_file_node = FileNode {
               attr: Some(proto_file_attr),
               file_type: proto_file_type,
               path: value.path,
               hash
            };
            snap_node_map.insert(key.0, proto_file_node); 
        }

        let splits = self.fs.splits.lock().unwrap().clone();
        let mut snap_split_map: HashMap<String, FileGrouped> = HashMap::new();

        for (key, value) in splits {
            let mut str_hash = String::new(); 

            for byte in key.iter() {
                str_hash.push_str(&byte.to_string());    
                str_hash.push(',');    
            }


            let mut group_breaks: Vec<u64> = Vec::new();
            for val in value.group_breaks {
                group_breaks.push(val as u64); 
            }
            let made_from = value.made_from.to_vec();

            let data_group = value.data_group;

            let mut group_type = Vec::new();

            //super confusing, but what is happening is it matched the filesystem grouptype, and
            //transforms it to a proto grouptype. since we are in the net file i don't need
            //rusty_net:: for the proto version, and since it is a match on the files it doesnt need
            //the datatypes::
            for grp_type in value.group_type {
                let typ = match grp_type {
                    GroupType::Same => GroupType::Same as i32,
                    GroupType::New => GroupType::New as i32,
                    GroupType::Deleted => GroupType::Deleted as i32 
                };
                group_type.push(typ);
            }

            let proto_file_grouped = FileGrouped {
                data_group,
                group_type,
                group_breaks,
                made_from
            };

            snap_split_map.insert(str_hash, proto_file_grouped);
        }

        //for loop iterate over hashmap save in new hasmap return that one
        let next_inode = *self.fs.next_inode.lock().unwrap();
        let free_inode = self.fs.free_inode.lock().unwrap().clone();
        let next_fh = self.fs.next_fh.load(Ordering::Relaxed);
        let atomic_ino = self.fs.atomic_ino.lock().unwrap().0;


        //construct the result with those variables and send it over
        let response = RustyCloudSnapshot {
            f_node: snap_node_map,
            next_inode,
            free_inode,
            next_fh,
            splits: snap_split_map,
            atomic_ino
        };


        Ok(tonic::Response::new(response))
    }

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
            println!("in server write");
            let inputs = request.get_ref();

            let len = self.fs.core_write(fuser::INodeNo(inputs.ino), &inputs.data, None);
            let  res_len: u64 = match len {
                Ok(size) => size as u64,
                Err(_) => 0_u64
            };

            let response = WriteRes {
                len: res_len,
                found: true,
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::WriteEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
    }

    async fn net_link(&self, request: tonic::Request<LinkReq>)
        -> Result<tonic::Response<LinkRes>, tonic::Status> {
            println!("in server unlink");
            let inputs = request.get_ref();

            let link_attr = self.fs.core_link(fuser::INodeNo(inputs.ino), fuser::INodeNo(inputs.new_ino), OsStr::new(&inputs.name), None).unwrap();

            let proto_file_attr = convert_fuse_attr(link_attr); 

            let response = LinkRes {
                found: true,
                attr: Some(proto_file_attr) 
            };

            let _ = self.tx.send(FsEvent{ 
                action: Some(fs_event::Action::LinkEv(inputs.clone())),
                origin_client_id: inputs.client_id,
            });

            Ok(tonic::Response::new(response))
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
