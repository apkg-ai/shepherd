use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use sqlx::{Sqlite, Transaction};
use tokio::sync::OwnedMutexGuard;

use super::{StorageError, Store};

/// How long a command waits for its turn before it answers `storage_busy`.
pub(crate) const WRITE_WAIT: Duration = Duration::from_secs(5);

pub(crate) struct CommandTx {
    tx: Transaction<'static, Sqlite>,
    // Fields drop in declaration order: a dropped CommandTx starts the rollback before it releases the turn.
    _turn: OwnedMutexGuard<()>,
}

impl Deref for CommandTx {
    type Target = Transaction<'static, Sqlite>;

    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}

impl DerefMut for CommandTx {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tx
    }
}

impl CommandTx {
    pub(crate) async fn commit(self) -> Result<(), sqlx::Error> {
        let CommandTx { tx, _turn } = self;
        tx.commit().await
    }

    pub(crate) async fn rollback(self) -> Result<(), sqlx::Error> {
        let CommandTx { tx, _turn } = self;
        tx.rollback().await
    }
}

impl Store {
    // Write reservation before reads (plan/05): the no-op UPDATE upgrades BEGIN to a write lock.
    pub(crate) async fn begin_command(&self) -> Result<CommandTx, StorageError> {
        let turn = tokio::time::timeout(self.write_wait, Arc::clone(&self.write_turn).lock_owned())
            .await
            .map_err(|_| StorageError::WriteWaitTimedOut)?;
        let mut tx = self.pool().begin().await?;
        let reserved = sqlx::query("UPDATE command_lock SET value=value WHERE id=1")
            .execute(&mut *tx)
            .await?;
        if reserved.rows_affected() != 1 {
            tx.rollback().await.ok();
            return Err(StorageError::Corrupt(
                "command_lock row missing; write serialization unavailable".into(),
            ));
        }
        Ok(CommandTx { tx, _turn: turn })
    }
}

#[cfg(test)]
mod tests;
