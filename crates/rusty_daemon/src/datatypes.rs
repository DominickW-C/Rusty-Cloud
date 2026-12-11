use fuser::{
    FileAttr,
    INodeNo
};

use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::fmt;

use tokio::runtime::Handle;
use tonic::transport::Channel;
pub mod rusty_net {
    tonic::include_proto!("rusty_net");
}

#[derive(Debug, Clone)]
pub enum NodeKind {
    //file data
    File { file_data: Vec<u8> },
    //if it was directory, name and inodeno
    Directory { children: HashMap<String, u64> },
    //symlink
    Symlink { target_ino: String }
}

#[derive(Debug, Clone)]
pub struct FileNode {
    pub attr: FileAttr,
    pub file_type: NodeKind,
    pub path: String,
    pub hash: Option<sha2::digest::Output<Sha256>>,
}

#[derive(Debug, Clone)]
pub struct RustyCloud {
    pub f_node: Arc<Mutex<HashMap<fuser::INodeNo, FileNode>>>,
    pub next_inode: Arc<Mutex<u64>>,
    pub free_inode: Arc<Mutex<Vec<u64>>>,
    //TODO: make a free_fh
    pub next_fh: Arc<AtomicU64>,
    pub splits: Arc<Mutex<HashMap<sha2::digest::Output<Sha256>, FileGrouped>>>,
    pub atomic_ino: Arc<Mutex<INodeNo>>,
    pub is_client: bool,
    //runtime and client for the net
    pub rt_handle: Handle,
    pub grpc_client: Option<rusty_net::rusty_net_proto_client::RustyNetProtoClient<Channel>>,
    pub next_client_id: Option<Arc<AtomicU64>>,
    pub client_id: Option<Arc<u64>>,

}

#[derive(Debug, PartialEq, Clone)]
pub enum GroupType {
    Same,
    New,
    Deleted
}

impl fmt::Display for GroupType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            GroupType::Same => {
                write!(f, "Grouping: Same")
            },
            GroupType::New => {
                write!(f, "Grouping: New")
            },
            GroupType::Deleted => {
                write!(f, "Grouping: Deleted")
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileGrouped {
    pub data_group: Vec<Vec<u8>>,
    //will be a vector where the index matches the group in data
    pub group_type: Vec<GroupType>,
    //tracks the lines at which a group break happened, going off the new file
    pub group_breaks: Vec<usize>,
    pub made_from: sha2::digest::Output<Sha256>
}

pub struct CoreCreateReturn {
    pub file_attr: FileAttr,
    pub fh: u64
}
