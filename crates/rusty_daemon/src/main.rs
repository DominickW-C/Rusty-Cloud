use fuser::{
    Filesystem,
    Request,
    INodeNo,
    FileHandle,
    FileAttr,
    FileType,
    RenameFlags,
    OpenFlags,
    LockOwner,
    ReplyData,
    ReplyAttr,
    ReplyEmpty,
    ReplyOpen,
    ReplyCreate,
    ReplyWrite,
    ReplyDirectory,
    ReplyEntry,
    WriteFlags,
    MountOption,
    Config,
    SessionACL,
    Errno,
    Generation,
    FopenFlags,
    BsdFileFlags,
    TimeOrNow,
};

use sha2::{Sha256, Digest};

use std::process::Output;
use std::collections::HashMap;
use core::time;
use std::time::UNIX_EPOCH;
use std::ffi::OsStr;
use std::path::Path;
use std::fmt;
use std::time::SystemTime;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{
    AtomicU64,
    Ordering
};

use std::env;

mod merging;
use crate::merging:: {
    split_by_changes,
    merge_file,
};

mod helpers;
use crate::helpers::{
    unwrap_parent_dir,
    new_inode_no,
    new_file_node,
};

mod datatypes;
use crate::datatypes::{
    FileNode,
    NodeKind,
    FileGrouped,
    GroupType,
    RustyCloud,
    CoreCreateReturn,
    rusty_net,
    rusty_net::*
};

mod net;
use crate::net::*;
use tokio::runtime;
use tokio::sync::broadcast;
use tonic::transport::Channel;

const TIMEOUT: time::Duration = time::Duration::new(2, 0);

impl RustyCloud {
    pub fn new(is_client: bool, rt_handle: runtime::Handle, grpc_client: Option<RustyNetProtoClient<Channel>>, client_id: Option<Arc<u64>>) -> Self {
        let next_inode =  Arc::new(Mutex::new(2));
        let free_inode = Arc::new(Mutex::new(Vec::new()));
        let f_node = Arc::new(Mutex::new(HashMap::new()));
        let splits = Arc::new(Mutex::new(HashMap::new()));
        let atomic_ino = Arc::new(Mutex::new(INodeNo(0)));
        //start at 3 to avoid any in,out,err confusion
        let next_fh = Arc::new(AtomicU64::new(3));

        let root_attr = FileAttr {
            ino: INodeNo(1),
            size: 0,
            blocks: 0,
            atime: UNIX_EPOCH,
            mtime: UNIX_EPOCH,
            ctime: UNIX_EPOCH,
            crtime: UNIX_EPOCH, 
            kind: FileType::Directory, 
            perm: 0o755,
            nlink: 2,
            uid: 0,
            gid: 0,
            rdev: 0,
            blksize: 4096,
            flags: 0
        };

        f_node.lock().unwrap().insert(fuser::INodeNo(1), FileNode {
            attr: root_attr,
            file_type: NodeKind::Directory { children: HashMap::new() },
            path: String::from("/"),
            hash: None,
        });

        let next_client_id = if !is_client {
            Some(Arc::new(AtomicU64::new(1)))
        } else {
            None
        };

        Self { 
            f_node, 
            next_fh, 
            next_inode, 
            free_inode, 
            splits, 
            atomic_ino, 
            is_client,
            rt_handle,
            grpc_client,
            next_client_id,
            client_id
        }
    }

    pub fn new_from_snap(is_client: bool, rt_handle: runtime::Handle, grpc_client: Option<RustyNetProtoClient<Channel>>, client_id: Option<Arc<u64>>, snapshot: RustyCloudSnapshot) -> Self {
        let mut f_node_map: HashMap<INodeNo, FileNode> = HashMap::new();

        let snap_node_map = snapshot.f_node;
        for (key, value) in snap_node_map {

            let fuse_file_attr = convert_proto_attr(value.attr.unwrap());

            let fuse_file_type = match value.file_type {
                    Some(file_node::FileType::NodeKindFile(nk_file)) => NodeKind::File {
                        file_data: nk_file.file_data
                    },
                    Some(file_node::FileType::NodeKindDirectory(nk_dir)) => NodeKind::Directory {
                        children: nk_dir.children
                    },
                    Some(file_node::FileType::NodeKindSymlink(nk_sym)) => NodeKind::Symlink {
                        target_ino: nk_sym.target_ino
                    },
                    None => panic!("not possible")
            };

            let hash = if value.hash.is_empty() {
                None
            } else {
                //creating a hash requires a array not a vec
                //into is a trait that can be implemented, and it is able to automatically infer
                //that it needs a sha256 through type inference at complimation 
                let arr: [u8; 32] = value.hash.try_into().expect("hash was invalid");
                Some(arr.into())
            };

            let fuse_file_node = FileNode {
                attr: fuse_file_attr,
                file_type: fuse_file_type,
                path: value.path,
                hash
            };
            f_node_map.insert(INodeNo(key), fuse_file_node); 
        }

        let mut splits_map: HashMap<sha2::digest::Output<Sha256>, FileGrouped> = HashMap::new();

        for (key, value) in snapshot.splits {
            let mut arr_hash: [u8; 32] = [0; 32]; 

            let bytes = key.split(',');
            let mut index = 0;
            for byte in bytes {
                if index == 32 { break }
                arr_hash[index] = byte.parse::<u8>().unwrap();    
                index += 1;
            }
            let hash = arr_hash.into();
            
            let mut group_breaks: Vec<usize> = Vec::new();
            for val in value.group_breaks {
                group_breaks.push(val as usize); 
            }

            let made_from_arr: [u8; 32] = value.made_from.try_into().expect("hash was invalid");
            let made_from = made_from_arr.into();

            let data_group = value.data_group;

            let mut group_type: Vec<GroupType> = Vec::new();
            for grp_type in value.group_type {
                //enums in proto are transferred as i32, changes it back
                let int_to_enum = rusty_net::GrpType::try_from(grp_type).expect("invalid group type");

                let typ = match int_to_enum {
                    rusty_net::GrpType::Same => GroupType::Same,
                    rusty_net::GrpType::New => GroupType::New,
                    rusty_net::GrpType::Unspecified => GroupType::Deleted
                };
                group_type.push(typ);
            }

            let proto_file_grouped = FileGrouped {
                data_group,
                group_type,
                group_breaks,
                made_from
            };

            splits_map.insert(hash, proto_file_grouped);
        }


        let next_client_id = if !is_client {
            Some(Arc::new(AtomicU64::new(1)))
        } else {
            None
        };

        let f_node = Arc::new(Mutex::new(f_node_map));
        let splits = Arc::new(Mutex::new(splits_map));
        let next_fh = Arc::new(AtomicU64::new(snapshot.next_fh));
        let next_inode = Arc::new(Mutex::new(snapshot.next_inode));
        let free_inode = Arc::new(Mutex::new(snapshot.free_inode));
        let atomic_ino = Arc::new(Mutex::new(INodeNo(snapshot.atomic_ino)));
        Self {
            f_node,
            next_fh,
            next_inode,
            free_inode,
            splits,
            atomic_ino,
            is_client,
            rt_handle,
            grpc_client,
            next_client_id,
            client_id
        }
    }

    pub fn core_setattr(&self, ino: INodeNo, size: Option<u64>, og_client: Option<u64>) -> Result<FileAttr, i32> {
        let mut ignore_net_call = false;
        let mut hash_m = self.f_node.lock().unwrap();
        println!("trying to unwrap inode {}", ino.0);
        let node = hash_m.get_mut(&ino).unwrap();
        //size can be none
        //NOTE: Check to see what is happening here
        match size {
            Some(re) => {
                node.attr.size = re;
                match &mut node.file_type {
                    NodeKind::File { file_data } => {
                        file_data.resize(re as usize, 0);                  
                    }
                    NodeKind::Directory { .. } => {
                        println!("doing nothing now here");
                    }, 
                    NodeKind::Symlink { .. } => {
                        println!("doing nothing now here");
                    }
                }
            }
            None => {
                println!("i don't know what will happen here");
                ignore_net_call = true;
            }
        }

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id && !ignore_net_call {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::SetattrReq { 
                ino: ino.0, 
                size: node.attr.size,
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_setattr(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

        Ok(node.attr)
    }

    pub fn core_mkdir(&self, parent: INodeNo, name: &OsStr, og_client: Option<u64>) -> Result<FileAttr, i32> {
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);
        let str_name =  name.to_str().unwrap();
        let str_ret = String::from(str_name);
        let ino_num: u64 = new_inode_no(self); 
        children.insert(str_ret.clone(), ino_num);

        let new_directory_attr: fuser::FileAttr = FileAttr {
            ino: INodeNo(ino_num),
            size: 0,
            blocks: 0,
            atime: UNIX_EPOCH,
            mtime: UNIX_EPOCH,
            ctime: UNIX_EPOCH,
            crtime:UNIX_EPOCH,
            kind: FileType::Directory,
            perm: 0o755,
            nlink: 2,
            uid: 0,
            gid: 0,
            rdev: 0,
            blksize: 4096,
            flags: 0
        };        

        let p_result = node_map.get(&parent).unwrap();

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::MkdirReq { 
                ino: parent.0, 
                name: str_ret.clone(),
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_mkdir(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

        let new_d_node: FileNode = new_file_node(&new_directory_attr, &p_result.path.clone(), &str_ret).unwrap();

        node_map.insert(INodeNo(ino_num), new_d_node);
        Ok(new_directory_attr)
    }

    pub fn core_rmdir(&self, parent: INodeNo, name: &OsStr, og_client: Option<u64>) {
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);

        let name_string = String::from(name.to_str().unwrap());
        let ino_num = children.remove(&name_string).unwrap();
        node_map.remove(&INodeNo(ino_num));
        self.free_inode.lock().unwrap().push(ino_num);

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };

        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::RmdirReq { 
                ino: parent.0, 
                name: name_string.clone(),
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_rmdir(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }
    }

    pub fn core_create(&self, parent: INodeNo, name: &OsStr, og_client: Option<u64>) -> Result<CoreCreateReturn, i32> {
        println!("creating a file");
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);
        //TODO: clean up var names
        let str_name =  name.to_str().unwrap();
        let str_ret = String::from(str_name);
        let ino_num: u64 = new_inode_no(self);
        children.insert(str_ret.clone(), ino_num);

        let new_file_attr: fuser::FileAttr = FileAttr {
            ino: INodeNo(ino_num),
            size: 0,
            blocks: 0,
            atime: UNIX_EPOCH,
            mtime: UNIX_EPOCH,
            ctime: UNIX_EPOCH,
            crtime:UNIX_EPOCH,
            kind: FileType::RegularFile,
            perm: 0o755,
            nlink: 1,
            uid: 0,
            gid: 0,
            rdev: 0,
            blksize: 4096,
            flags: 0
        };
        //WARNING: might be inefficient but code is a lot better
        let p_result = node_map.get(&parent).unwrap();
        let new_f_node: FileNode = new_file_node(&new_file_attr, &p_result.path.clone(), &str_ret).unwrap();
        node_map.insert(INodeNo(ino_num), new_f_node);

        let fh = self.next_fh.fetch_add(1, Ordering::Relaxed);

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::CreateReq { 
                ino: parent.0, 
                name: str_ret.clone(),
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_create(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

        Ok(CoreCreateReturn {
            file_attr: new_file_attr,
            fh,
        })
    }

    pub fn core_rename(&self, parent: INodeNo, name: &OsStr, newparent: INodeNo,
        newname: &OsStr, og_client: Option<u64>) -> bool {
        let return_val: bool;
        println!("rename of a file is happening");
        println!("new name is {:?}", newname);
        let mut node_map = self.f_node.lock().unwrap(); 
        let mut a_ino = self.atomic_ino.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);
        let old_name: String = String::from(name.to_str().unwrap());
        let new_name: String = String::from(newname.to_str().unwrap());
        match children.get_mut(&old_name) {
            Some(_) => {
                let ino: u64 = children.remove(&old_name).unwrap(); 
                *a_ino = INodeNo(ino);
                if parent == newparent {
                    children.insert(new_name.clone(), ino);
                    return_val = true;
                } else {
                    let new_children = unwrap_parent_dir(&mut node_map, newparent);
                    new_children.insert(new_name.clone(), ino);
                    return_val = true;
                }
                //need to update the path of it also
                match node_map.get_mut(&INodeNo(ino)) {
                    Some(node) => {
                        while node.path.pop().unwrap() != '/' {}
                        node.path.push('/');
                        node.path.insert_str(node.path.len(), newname.to_str().unwrap());
                    }
                    None => {
                        println!("should never happen");
                    }
                }
            } 
            None => {
                println!("could not find file to rename");
                return_val = false;
            }
        }

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::RenameReq { 
                ino: parent.0, 
                name: old_name,
                new_ino: newparent.0,
                new_name,
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_rename(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

        return_val
    }

    pub fn core_link(&self, ino: INodeNo, newparent: INodeNo, newname: &OsStr, og_client: Option<u64>) -> Result<FileAttr, Errno> {
        #[allow(clippy::needless_late_init)]
        let ret_attr: Result<FileAttr, Errno>;

        let mut node_map = self.f_node.lock().unwrap();
        // ino is the file we are trying to link to a new parent
        // needs to be mutable to increment the links
        let file_node = node_map.get_mut(&ino).unwrap();
        file_node.attr.nlink += 1;
        let attr_copy = file_node.attr;
        if matches!(file_node.file_type, NodeKind::File { .. }) {
            //good to create the link
            let name_str = newname.to_str().unwrap();
            let ret_str = String::from(name_str);
            let children = unwrap_parent_dir(&mut node_map, newparent);
            //now the file exists in the new parent
            children.insert(ret_str, ino.0);
            ret_attr = Ok(attr_copy);

        } else {
            println!("hard link error, not a file");
            ret_attr = Err(Errno::ENOENT);
        }

        let og_client_id = og_client.unwrap_or_default();
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::LinkReq { 
                ino: ino.0, 
                name: String::from(newname.to_str().unwrap()),
                new_ino: newparent.0,
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_link(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }
        ret_attr
    }

    pub fn core_unlink(&self, parent: INodeNo, name: &OsStr, og_client: Option<u64>) {
        println!("unlinking a file");
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);
        let name_string = String::from(name.to_str().unwrap());
        let ino_num = children.remove(&name_string).unwrap();

        //removed from the parent, although if it was a link we want to 
        //keep the other reference to it
        let file_node = node_map.get_mut(&INodeNo(ino_num)).unwrap();
        if file_node.attr.nlink > 1 {
            file_node.attr.nlink -= 1;
        } else {
            node_map.remove(&INodeNo(ino_num));
            self.free_inode.lock().unwrap().push(ino_num);
        }

        let og_client_id = og_client.unwrap_or_default(); 
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::UnlinkReq { 
                ino: parent.0, 
                name: name_string.clone(),
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_unlink(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

    }

    pub fn core_symlink(&self, parent: INodeNo, link_name: &OsStr, target: &Path, og_client: Option<u64>) -> Result<FileAttr, i32> {
        let mut node_map = self.f_node.lock().unwrap();

        let sym_ino: u64 = new_inode_no(self);
        let children = unwrap_parent_dir(&mut node_map, parent);
        let sym_str: &str = link_name.to_str().unwrap();
        children.insert(String::from(sym_str), sym_ino);

        //now the sym link exists in parent, add to node_map 
        let sym_attr = FileAttr {
            ino: INodeNo(sym_ino),
            size: 0,
            blocks: 0,
            atime: UNIX_EPOCH,
            mtime: UNIX_EPOCH,
            ctime: UNIX_EPOCH,
            crtime:UNIX_EPOCH,
            kind: FileType::Symlink,
            perm: 0o755,
            nlink: 2,
            uid: 0,
            gid: 0,
            rdev: 0,
            blksize: 4096,
            flags: 0
        };
        let p_node = node_map.get(&parent).unwrap();
        let sym_node = FileNode {
            attr: sym_attr,
            file_type: NodeKind::Symlink { target_ino: String::from(target.to_str().unwrap()) }, 
            path: p_node.path.clone() + sym_str,
            hash: None,
        };
        node_map.insert(INodeNo(sym_ino), sym_node);

        let og_client_id = og_client.unwrap_or_default(); 
        let self_client_id = match self.client_id.as_deref() {
            Some(id) => *id,
            None => u64::MAX 
        };
        if self.is_client && self_client_id == og_client_id {
            let mut client = match self.grpc_client.clone() {
                Some(cli) => cli,
                None => {
                    panic!("tried to send a client request from a server");
                }
            };
            let req = rusty_net::SymlinkReq { 
                ino: parent.0, 
                name: link_name.to_str().unwrap().to_string(),
                target: target.to_str().unwrap().to_string(),
                client_id: *self.client_id.as_deref().unwrap()
            };
            let request = tonic::Request::new(req);

            //move it forcing ownership to all variables inside the async
            self.rt_handle.spawn(async move {
                match client.net_symlink(request).await {
                    Ok(_) => {
                        println!("success in sending client data to server");
                    }
                    Err(err) => {
                        println!("error when sending client data");
                        println!("{}", err);
                    }
                }
            });
        }

        Ok(sym_attr)
    }

    pub fn core_write(&self, ino: INodeNo, data: &[u8], og_client: Option<u64>) -> Result<u32, Errno> {
        let amount_written: Result<u32, Errno>;

        //make sure that we are writing to a file not a dir
        let mut node_map = self.f_node.lock().unwrap();
        let mut splits = self.splits.lock().unwrap();

        let atomic_ino = self.atomic_ino.lock().unwrap();
        let mut atomic_path = String::new();
        let mut atomic_hash: Option<sha2::digest::Output<Sha256>> = None; 

        //writes when we are dealing with a text editor that does atomic file saves (vim)
        match node_map.get_mut(&atomic_ino) {
            Some(node) => {
                println!("path of the found inode was ");
                println!("{:?}", node.path);
                //this is okayt because it is about to be deleted
                node.path.pop().unwrap();
                atomic_path = node.path.clone();
                atomic_hash = node.hash;
            }
            None => {
                println!("did not find an atomic inode");
            }
        }

        match node_map.get_mut(&ino) {
            Some(node) => {
                match &mut node.file_type {
                    NodeKind::File { file_data } => {
                        let mut old_hash = node.hash.unwrap();
                        println!("looking for hash {:?}", old_hash);
                        //generates the new hash
                        let file_hash = Sha256::digest(data); 

                        //nothing happened, return 
                        if file_hash == old_hash {
                            return Ok(data.len() as u32);
                        }
                        //while this might seem unsafe, will only ever be equal if it found a node
                        if node.path == atomic_path {
                            println!("atomic file was saved");
                            old_hash = atomic_hash.unwrap();
                        }
                        match splits.get_mut(&old_hash) {
                            Some(old_file_group) => {

                                //create a new group struct 
                                let mut new_file_group: FileGrouped = split_by_changes(old_file_group, data.to_vec(), file_hash);
                                //println!("new file group data was {:?}", new_file_group.data_group);


                                let new_file_data: Vec<u8> = merge_file(old_file_group, &new_file_group);
                                //println!("new file data after merge was {:?}", new_file_data);

                                for ii in 0..old_file_group.group_type.len() {
                                    for yy in 0..new_file_group.group_type.len() {
                                        if old_file_group.data_group[ii] == new_file_group.data_group[yy] {
                                            new_file_group.group_type[yy] = GroupType::Same;
                                        } 
                                    }
                                }
                                //remove the old hash from the list
                                splits.remove(&old_hash);

                                /*
                                   for ty in 0..new_file_group.group_type.len() {
                                   new_file_group.group_type[ty] = GroupType::Same;

                                   }
                                   */
                                println!("inserting hash into splits {:?}", file_hash);
                                splits.insert(file_hash, new_file_group);
                                node.hash = Some(file_hash);

                                for ch in new_file_data.iter() {
                                    file_data.push(*ch);
                                }

                                //gaslight text editors that they  wrote as much as expected
                                amount_written = Ok(data.len() as u32);
                            },
                            None => {
                                println!("was looking for hash {:?}", old_hash);
                                //TODO: we are looking for a different split causing an error, find
                                //the correct split to look for
                                println!("assuming first file write");
                                //this was the first file write so it will be one block of same
                                let base_data = vec![data.to_vec()];
                                let group_types = vec![GroupType::Same];
                                let base_group = FileGrouped {
                                    data_group: base_data,
                                    group_type: group_types,
                                    group_breaks: Vec::new(),
                                    made_from: file_hash
                                };

                                splits.insert(file_hash, base_group);
                                println!("instered {:?} into splits", file_hash);
                                for ch in data.iter() {
                                    file_data.push(*ch);
                                }

                                //updated the file so we must update the current hah of it also
                                node.hash = Some(file_hash);

                                amount_written = Ok(data.len() as u32);
                            }
                        }

                        //if I write to a file, take the old hash and look for it in the splits
                        //hashmap, if it is not found, for now assume that it is a new file and its
                        //the first write, if it was found, split the new data, and compare that
                        //split to the split saved for the old file. after delete the split for the
                        //old file, and insert the split for the new one

                        /*
                           if merge_needed(node.hash.unwrap(), file_hash) {
                           node.hash = Some(file_hash);
                           println!("new file hash is now {:?}", file_hash);

                           }
                           */

                    }
                    NodeKind::Directory { .. } => {
                        println!("WRITE: can't write to a dir");
                        amount_written = Err(Errno::ENOENT)
                    }
                    NodeKind::Symlink { .. } => {
                        println!("WRITE: can't write to symlink");
                        amount_written = Err(Errno::ENOENT)
                    }
                } 
            }
            None => {
                println!("write error, could not find file in system");
                amount_written = Err(Errno::ENOENT);
            }
        };
        if amount_written.is_ok() {
            let og_client_id = og_client.unwrap_or_default(); 
            let self_client_id = match self.client_id.as_deref() {
                Some(id) => *id,
                None => u64::MAX 
            };
            if self.is_client && self_client_id == og_client_id {
                let mut client = match self.grpc_client.clone() {
                    Some(cli) => cli,
                    None => {
                        panic!("tried to send a client request from a server");
                    }
                };
                let req = rusty_net::WriteReq { 
                    ino: ino.0, 
                    data: data.to_vec(),
                    client_id: *self.client_id.as_deref().unwrap()
                };
                let request = tonic::Request::new(req);

                //move it forcing ownership to all variables inside the async
                self.rt_handle.spawn(async move {
                    match client.net_write(request).await {
                        Ok(_) => {
                            println!("success in sending client data to server");
                        }
                        Err(err) => {
                            println!("error when sending client data");
                            println!("{}", err);
                        }
                    }
                });
            }


        };

        amount_written
    } 
}

impl fmt::Display for RustyCloud {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let root_node = INodeNo(1); 
        let hash_m = self.f_node.lock().unwrap(); 
        let root_file_node = match hash_m.get(&root_node) { 
            Some(r) => r, 
            None => {
                return write!(f, "error displaying information") 
            }
        };
        let inode = root_file_node.attr.ino;
        let size = root_file_node.attr.size;

        write!(f, "inode: {} \n size: {}\n", inode, size)
    }
}
impl Filesystem for RustyCloud {

    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        //find the parent file
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, parent);
        let name_str = name.to_str().unwrap();

        //find if child exists
        match children.get(name_str) {
            Some(inum) => {
                let inode = INodeNo(*inum);
                let file_node = node_map.get_mut(&inode).unwrap();
                //if it was a file, we want to update the size
                //NOTE: can probably clean up
                match &file_node.file_type {
                    NodeKind::File { file_data } => {
                        file_node.attr.size = file_data.len() as u64;
                    }
                    NodeKind::Directory { .. } => {},
                    //TODO: filesize might be wrong for symlinksj
                    NodeKind::Symlink { .. } => {
                    }

                };
                reply.entry(&TIMEOUT, &file_node.attr, Generation(0))
            },
            None => {
                println!("no file matching");
                reply.error(Errno::ENOENT)
            }
        }

    }

    fn getattr(&self, _req: &Request, ino: INodeNo, _fh: Option<FileHandle>, reply: ReplyAttr) {
        let mut node_map = self.f_node.lock().unwrap();
        let node = node_map.get_mut(&ino).unwrap();
        match &mut node.file_type {
            NodeKind::File { file_data } => {
                node.attr.size = file_data.len() as u64;
                reply.attr(&TIMEOUT, &node.attr)
            }
            NodeKind::Directory { .. } => {
                reply.attr(&TIMEOUT, &node.attr)
            }
            NodeKind::Symlink { .. } => {
                reply.attr(&TIMEOUT, &node.attr)
            }
        }
    }

    fn setattr(&self, _req: &Request, ino: INodeNo, _mode: Option<u32>, _uid: Option<u32>, _gid: Option<u32>, size: Option<u64>,
        _attime: Option<TimeOrNow>, _mtime: Option<TimeOrNow>, _ctime: Option<SystemTime>, _fh: Option<FileHandle>, 
        _crtime: Option<SystemTime>, _chgtime: Option<SystemTime>, _bkuptime: Option<SystemTime>, _flags: Option<BsdFileFlags>, reply: ReplyAttr) {

        let og_id = self.client_id.as_deref().copied();

        let core_setattr_result = self.core_setattr(ino, size, og_id).unwrap();

        reply.attr(&TIMEOUT, &core_setattr_result)
    }

    fn create(&self, _req: &Request, parent: INodeNo, name: &OsStr, _mode: u32, _umask: u32, _flags: i32, reply: ReplyCreate) {
        let og_id = self.client_id.as_deref().copied();

        let core_create_result = self.core_create(parent, name, og_id).unwrap();

        reply.created(
            &TIMEOUT, 
            &core_create_result.file_attr, 
            Generation(0), 
            FileHandle(core_create_result.fh), 
            FopenFlags::empty()
        )
    }

    fn mkdir(&self, _req: &Request, parent: INodeNo, name: &OsStr, _mode: u32, _umask: u32, reply: ReplyEntry) {
        let og_id = self.client_id.as_deref().copied();
        let new_directory_attr = self.core_mkdir(parent, name, og_id).unwrap();   
        reply.entry(&TIMEOUT, &new_directory_attr, Generation(0));
    }

    fn rmdir(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let og_id = self.client_id.as_deref().copied();

        self.core_rmdir(parent, name, og_id);
        reply.ok();
    }

    fn unlink(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let og_id = self.client_id.as_deref().copied();

        self.core_unlink(parent, name, og_id);

        reply.ok();
    }

    fn rename(&self, _req: &Request, parent: INodeNo, name: &OsStr, newparent: INodeNo, 
        newname: &OsStr, _flags: RenameFlags, reply: ReplyEmpty) {
        let og_id = self.client_id.as_deref().copied();

        let is_ok = self.core_rename(parent, name, newparent, newname, og_id);

        if is_ok {
            reply.ok()
        } else {
            reply.error(Errno::ENOENT)
        }
    }

    fn open(&self, _req: &Request, _ino: INodeNo, _flags: OpenFlags, reply: ReplyOpen) {
        let fh = self.next_fh.fetch_add(1, Ordering::Relaxed);
        reply.opened(FileHandle(fh), FopenFlags::empty());
    }

    fn read(&self, _req: &Request, ino: INodeNo, _fh: FileHandle, _offset: u64, _size: u32, 
        _flags: OpenFlags, _lock_owner: Option<LockOwner>, reply: ReplyData) {
        let node_map = self.f_node.lock().unwrap();
        //file def exists, just unwrap
        let file_node = node_map.get(&ino).unwrap();
        match &file_node.file_type {
            NodeKind::File { file_data } => {
                reply.data(file_data);   
            }
            NodeKind::Directory { .. } => {
                println!("read error, reading a dir");
                reply.error(Errno::ENOENT);
            }
            NodeKind::Symlink { .. } => {
                //TODO: read a symlink
                //will need to access the symlink data so dont leave ..
                println!("TODO: read the symlink parent data");

            }
        }; 
    }

    fn readdir(&self, _req: &Request, ino: INodeNo, _fh: FileHandle, offset: u64, mut reply: ReplyDirectory) {
        //TODO: Break out of loop if add is full? and then call this function again

        //hashmap of f_nodes
        let mut node_map = self.f_node.lock().unwrap();
        let children = unwrap_parent_dir(&mut node_map, ino);
        let child_files = children.clone();
        //string (name), u64 (inode)
        for (i, (name, ino)) in child_files.iter().enumerate().skip(offset as usize) {
            //now get the type of file it is 
            let file_node = node_map.get(&INodeNo(*ino)).unwrap();
            let ft = match file_node.file_type {
                NodeKind::Directory { .. } => FileType::Directory, 
                NodeKind::File { .. } => FileType::RegularFile,
                NodeKind::Symlink { .. } => FileType::Symlink 
            };
            let buffer_full = reply.add(INodeNo(*ino), (i + 1) as u64, ft, name);
            if buffer_full {
                break;
            }


        }
        reply.ok();
    }

    fn write(&self, _req: &Request, ino: INodeNo, _fh:FileHandle, _offset: u64, data: &[u8], 
        _write_flags: WriteFlags, _flags: OpenFlags, _lock_owner: Option<LockOwner>, reply: ReplyWrite) {
        let og_id = self.client_id.as_deref().copied();

        let write_len = self.core_write(ino, data, og_id).unwrap();

        reply.written(write_len);
    }

    fn link(&self, _req: &Request, ino: INodeNo, newparent: INodeNo, newname: &OsStr, reply: ReplyEntry)  {
        let og_id = self.client_id.as_deref().copied();

        let link_attr = self.core_link(ino, newparent, newname, og_id);
        match link_attr {
            Ok(attr) => {
                reply.entry(&TIMEOUT, &attr, Generation(0));
            },
            Err(_) => {
                reply.error(Errno::ENOENT);
            }
        };
    }

    fn symlink (&self, _req: &Request, parent: INodeNo, link_name: &OsStr, target: &Path, reply: ReplyEntry) {
        let og_id = self.client_id.as_deref().copied();

        let sym_attr = self.core_symlink(parent, link_name, target, og_id).unwrap();

        reply.entry(&TIMEOUT, &sym_attr, Generation(0));
    }

    fn readlink(&self, _req: &Request, ino: INodeNo, reply: ReplyData) {
        let node_map = self.f_node.lock().unwrap();
        let link_node = &node_map.get(&ino).unwrap().file_type; 

        if let NodeKind::Symlink { target_ino } = link_node {
            reply.data(target_ino.as_bytes());
        } else {
            println!("tried reading non symlink as symlink");
            reply.error(Errno::ENOENT)
        }
    }

    fn release(&self, _req: &Request, _ino: INodeNo, _fh: FileHandle, _flags: OpenFlags, _lock_owner: Option<LockOwner>,
        _flush: bool, reply: ReplyEmpty) {
        reply.ok()
    }
}

#[tokio::main]
async fn main () -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    //sets default options
    let mut options = Config::default();
    //changes the mount_options to auto unmount
    options.mount_options = vec![
        MountOption::AutoUnmount
    ];
    //lets any user access the filesystem
    options.acl = SessionACL::All;

    /*
     * cargo run: test
     * cargo host: host on localhost:9987
     * cargo connect [ip] [port] [mount location]
     */
    if args.len() == 1 {
        let mountpoint = Path::new("/home/domc/rusty_cloud/fs_test");
        println!("starting for testing");

        let rusty_cloud_fs = RustyCloud::new(false, runtime::Handle::current(), None, None);
        //mounts the filesystem
        let mounted_fs = fuser::mount(rusty_cloud_fs, mountpoint, &options);

        //only called if there was an error when mounting
        if let Err(e) = mounted_fs {
            println!("error encounted when trying to mount the filesystem");
            println!("{}", e);
        }
        Ok(())
    } else if args[1] == "host" {
        //change to 0.0.0.0 if hosting for a server 
        //keep if only using local
        println!("starting as a host...");
        let addr = "127.0.0.1:9987".parse()?;

        let (tx, mut _rx1) = broadcast::channel(32);

        let rusty_cloud_fs = RustyCloud::new(false, runtime::Handle::current(), None, None);
        // a server does not need the FS mounted
        //let mounted_fs = fuser::mount(rusty_cloud_fs, mountpoint, &options);

        let net_service = RustyNetProtoService{ 
            fs: rusty_cloud_fs,
            tx
        };

        Server::builder()
            .add_service(RustyNetProtoServer::new(net_service))
            .serve(addr)
            .await?;

        Ok(())

    } else if args[1] == "connect" {
        let mountpoint = Path::new(&args[4]);
        println!("connecting to server {} on port {}...", args[2], args[3]);

        //string concatenation
        let str_1 = String::from("http://");
        let str_2 = str_1 + &args[2];
        let str_3 = str_2 + ":";
        let connect_str = str_3 + &args[3];

        let mut client = RustyNetProtoClient::connect(connect_str).await?;

        //let mut sync_with_snap = client.

        let mut stream = client.subscribe(
            rusty_net::SubscribeReq {
                client_id: 0
            }
        ).await?.into_inner();

        let id_from_server = match stream.message().await? {
            Some(FsEvent {
                action: Some(fs_event::Action::AssignedClientId(id)),
                origin_client_id: 0,
            }) => id, 
            _ => 0  
        };

        let snapshot = client.sync_client(
            rusty_net::SubscribeReq {
                client_id: 0
            }
        ).await?.into_inner();

        //this is a terrible way to deal with this but it works
        if id_from_server == 0 {
            panic!("problem getting a id from the server");
        }

        //rusty cloud uses arc types and derives clone so doing this instea clones the pointers and
        //not the actual data
        let rusty_cloud_fs = RustyCloud::new_from_snap(true, runtime::Handle::current(), Some(client.clone()), Some(Arc::new(id_from_server)), snapshot);
        let rusty_fs_clone = rusty_cloud_fs.clone();

        tokio::spawn(async move {
            while let Ok(Some(event)) = stream.message().await {
                process_fs_event(&rusty_fs_clone, event);
            }
        });

        let mounted_fs = fuser::mount(rusty_cloud_fs, mountpoint, &options);
        if let Err(e) = mounted_fs {
            println!("An error occured when mounting the filesystem as a client");            
            println!("{}", e);
        }

        Ok(())
    } else {
        println!("Error: invalid start");
        Ok(())
    }
}
