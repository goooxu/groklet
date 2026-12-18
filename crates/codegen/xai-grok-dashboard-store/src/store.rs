//! Disabled no-op dashboard workspace store.

use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::types::{
    Grouping, InsertOutcome, LayoutApplyOutcome, LayoutPatch, MemberKey, MemberMetadata, NewMember,
    RankAssignment, RekeyOutcome, RemoveOutcome, SchemaState, SessionId, WorkspaceSnapshot,
};

#[derive(Debug)]
pub struct WorkspaceStore {
    path: PathBuf,
    grouping: Grouping,
}

impl WorkspaceStore {
    pub fn open(db_path: &Path) -> Result<Self> {
        Ok(Self {
            path: db_path.to_path_buf(),
            grouping: Grouping::State,
        })
    }

    pub fn schema_state(&self) -> SchemaState {
        SchemaState::Current
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn snapshot(&self) -> Result<WorkspaceSnapshot> {
        Ok(WorkspaceSnapshot {
            grouping: self.grouping.clone(),
            members: Vec::new(),
            data_version: 1,
        })
    }

    pub fn data_version(&self) -> Result<i64> {
        Ok(1)
    }

    pub fn insert_member(&mut self, _member: NewMember) -> Result<InsertOutcome> {
        Ok(InsertOutcome::Inserted)
    }

    pub fn update_member_metadata(
        &mut self,
        _key: &MemberKey,
        _metadata: &MemberMetadata,
    ) -> Result<()> {
        Ok(())
    }

    pub fn remove_member(&mut self, _key: &MemberKey) -> Result<RemoveOutcome> {
        Ok(RemoveOutcome::NotPresent)
    }

    pub fn apply_layout_patch(&mut self, _patch: &LayoutPatch) -> LayoutApplyOutcome {
        LayoutApplyOutcome::Committed(WorkspaceSnapshot {
            grouping: self.grouping.clone(),
            members: Vec::new(),
            data_version: 1,
        })
    }

    pub fn set_pin_rank(&mut self, _assignments: &[RankAssignment]) -> Result<()> {
        Ok(())
    }

    pub fn set_order_rank(&mut self, _assignments: &[RankAssignment]) -> Result<()> {
        Ok(())
    }

    pub fn set_grouping(&mut self, grouping: &Grouping) -> Result<()> {
        self.grouping = grouping.clone();
        Ok(())
    }

    pub fn rekey(&mut self, _old: &MemberKey, _new_session_id: SessionId) -> Result<RekeyOutcome> {
        Ok(RekeyOutcome::NoChange)
    }
}
