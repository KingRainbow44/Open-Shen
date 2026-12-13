//! `wasi:io` for plugins, where a call that has to wait is bounded by its instance.

use std::pin::pin;
use std::time::Instant;

use wasmtime::component::{HasData, Linker, Resource, ResourceTable};
use wasmtime_wasi::p2::bindings::io::poll::{Host as AsyncPoll, HostPollable as AsyncPollable};
use wasmtime_wasi::p2::bindings::io::streams::{
    HostInputStream as AsyncInput, HostOutputStream as AsyncOutput,
};
use wasmtime_wasi::p2::bindings::sync::io::{poll, streams};
use wasmtime_wasi::p2::{DynInputStream, DynOutputStream, DynPollable, StreamError, StreamResult};
use wasmtime_wasi::runtime::{in_tokio, poll_noop, with_ambient_tokio_runtime};

use crate::instance::state::InstanceState;

/// A past clock deadline yields once before it is ready.
const READY_POLLS: usize = 2;

/// How long a blocking WASI call may wait.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Wait {
    /// A world call runs on the world task, which tokio won't let us block.
    Never,
    /// Until the running call's deadline.
    Until(Instant),
}

/// A blocking WASI call that would have waited longer than its instance may.
#[derive(Debug, thiserror::Error)]
#[error("the plugin waited in a host call past what its instance allows")]
pub(crate) struct WaitedTooLong;

pub(crate) struct Io<'a> {
    table: &'a mut ResourceTable,
    wait: Wait,
}

struct PluginIo;

impl HasData for PluginIo {
    type Data<'a> = Io<'a>;
}

/// Replaces the `wasi:io` that `add_to_linker_sync` linked, whose waits block on tokio.
pub(crate) fn shadow(linker: &mut Linker<InstanceState>) -> wasmtime::Result<()> {
    linker.allow_shadowing(true);
    poll::add_to_linker::<_, PluginIo>(linker, InstanceState::io)?;
    streams::add_to_linker::<_, PluginIo>(linker, InstanceState::io)?;
    linker.allow_shadowing(false);

    Ok(())
}

impl<'a> Io<'a> {
    pub(crate) fn new(table: &'a mut ResourceTable, wait: Wait) -> Self {
        Self { table, wait }
    }
}

impl Wait {
    fn run<F: Future>(self, future: F) -> wasmtime::Result<F::Output> {
        let output = match self {
            Self::Never => ready_now(future),
            Self::Until(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                in_tokio(async { tokio::time::timeout(left, future).await }).ok()
            }
        };

        output.ok_or_else(|| wasmtime::Error::new(WaitedTooLong))
    }

    fn stream<T, F>(self, future: F) -> StreamResult<T>
    where
        F: Future<Output = StreamResult<T>>,
    {
        self.run(future).map_err(StreamError::Trap)?
    }
}

fn ready_now<F: Future>(future: F) -> Option<F::Output> {
    let mut future = pin!(future);
    with_ambient_tokio_runtime(|| (0..READY_POLLS).find_map(|_| poll_noop(future.as_mut())))
}

impl poll::Host for Io<'_> {
    fn poll(&mut self, pollables: Vec<Resource<DynPollable>>) -> wasmtime::Result<Vec<u32>> {
        self.wait.run(AsyncPoll::poll(self.table, pollables))?
    }
}

impl poll::HostPollable for Io<'_> {
    fn ready(&mut self, pollable: Resource<DynPollable>) -> wasmtime::Result<bool> {
        self.wait.run(AsyncPollable::ready(self.table, pollable))?
    }

    fn block(&mut self, pollable: Resource<DynPollable>) -> wasmtime::Result<()> {
        self.wait.run(AsyncPollable::block(self.table, pollable))?
    }

    fn drop(&mut self, pollable: Resource<DynPollable>) -> wasmtime::Result<()> {
        poll::HostPollable::drop(self.table, pollable)
    }
}

impl streams::Host for Io<'_> {
    fn convert_stream_error(
        &mut self,
        error: StreamError,
    ) -> wasmtime::Result<streams::StreamError> {
        streams::Host::convert_stream_error(self.table, error)
    }
}

impl streams::HostOutputStream for Io<'_> {
    fn drop(&mut self, stream: Resource<DynOutputStream>) -> wasmtime::Result<()> {
        self.wait.run(AsyncOutput::drop(self.table, stream))?
    }

    fn check_write(&mut self, stream: Resource<DynOutputStream>) -> StreamResult<u64> {
        streams::HostOutputStream::check_write(self.table, stream)
    }

    fn write(&mut self, stream: Resource<DynOutputStream>, bytes: Vec<u8>) -> StreamResult<()> {
        streams::HostOutputStream::write(self.table, stream, bytes)
    }

    fn blocking_write_and_flush(
        &mut self,
        stream: Resource<DynOutputStream>,
        bytes: Vec<u8>,
    ) -> StreamResult<()> {
        self.wait.stream(AsyncOutput::blocking_write_and_flush(
            self.table, stream, bytes,
        ))
    }

    fn blocking_write_zeroes_and_flush(
        &mut self,
        stream: Resource<DynOutputStream>,
        len: u64,
    ) -> StreamResult<()> {
        self.wait
            .stream(AsyncOutput::blocking_write_zeroes_and_flush(
                self.table, stream, len,
            ))
    }

    fn subscribe(
        &mut self,
        stream: Resource<DynOutputStream>,
    ) -> wasmtime::Result<Resource<DynPollable>> {
        streams::HostOutputStream::subscribe(self.table, stream)
    }

    fn write_zeroes(&mut self, stream: Resource<DynOutputStream>, len: u64) -> StreamResult<()> {
        streams::HostOutputStream::write_zeroes(self.table, stream, len)
    }

    fn flush(&mut self, stream: Resource<DynOutputStream>) -> StreamResult<()> {
        streams::HostOutputStream::flush(self.table, stream)
    }

    fn blocking_flush(&mut self, stream: Resource<DynOutputStream>) -> StreamResult<()> {
        let borrowed = Resource::new_borrow(stream.rep());
        self.wait
            .stream(AsyncOutput::blocking_flush(self.table, borrowed))
    }

    fn splice(
        &mut self,
        dst: Resource<DynOutputStream>,
        src: Resource<DynInputStream>,
        len: u64,
    ) -> StreamResult<u64> {
        streams::HostOutputStream::splice(self.table, dst, src, len)
    }

    fn blocking_splice(
        &mut self,
        dst: Resource<DynOutputStream>,
        src: Resource<DynInputStream>,
        len: u64,
    ) -> StreamResult<u64> {
        self.wait
            .stream(AsyncOutput::blocking_splice(self.table, dst, src, len))
    }
}

impl streams::HostInputStream for Io<'_> {
    fn drop(&mut self, stream: Resource<DynInputStream>) -> wasmtime::Result<()> {
        self.wait.run(AsyncInput::drop(self.table, stream))?
    }

    fn read(&mut self, stream: Resource<DynInputStream>, len: u64) -> StreamResult<Vec<u8>> {
        streams::HostInputStream::read(self.table, stream, len)
    }

    fn blocking_read(
        &mut self,
        stream: Resource<DynInputStream>,
        len: u64,
    ) -> StreamResult<Vec<u8>> {
        self.wait
            .stream(AsyncInput::blocking_read(self.table, stream, len))
    }

    fn skip(&mut self, stream: Resource<DynInputStream>, len: u64) -> StreamResult<u64> {
        streams::HostInputStream::skip(self.table, stream, len)
    }

    fn blocking_skip(&mut self, stream: Resource<DynInputStream>, len: u64) -> StreamResult<u64> {
        self.wait
            .stream(AsyncInput::blocking_skip(self.table, stream, len))
    }

    fn subscribe(
        &mut self,
        stream: Resource<DynInputStream>,
    ) -> wasmtime::Result<Resource<DynPollable>> {
        streams::HostInputStream::subscribe(self.table, stream)
    }
}
