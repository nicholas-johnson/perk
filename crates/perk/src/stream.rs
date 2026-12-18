//! Ordered or parallel, pull-driven HTML. A pending resolver belongs to the HTTP body,
//! so dropping the body cancels the resolver without any background tasks.
use crate::BoxFut;
use axum::body::Bytes;
use futures_util::stream::FuturesUnordered;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

type Task = BoxFut<'static, String>;

pub struct HtmlStream {
    shell: Bytes,
    mode: Mode,
}

enum Mode {
    Ordered {
        cursor: usize,
        sections: VecDeque<(usize, Task)>,
    },
    Parallel {
        prefix: Option<Bytes>,
        pending: FuturesUnordered<Section>,
    },
}

// Keep the slot with its future. FuturesUnordered polls woken tasks only,
// so a ready fragment does not rescan all the slower resolvers.
struct Section(usize, Task);

impl Future for Section {
    type Output = (usize, String);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let html = ready!(self.1.as_mut().poll(cx));
        Poll::Ready((self.0, html))
    }
}

impl HtmlStream {
    /// Emit the shell, complete fragments in readiness order, then the payload.
    #[doc(hidden)]
    pub fn parallel(html: String, tail: usize, sections: Vec<(usize, Task)>) -> Self {
        let mut shell = Bytes::from(html);
        let prefix = Some(shell.split_to(tail));
        let pending = sections
            .into_iter()
            .enumerate()
            .map(|(slot, (_, task))| Section(slot, task))
            .collect();
        Self {
            shell,
            mode: Mode::Parallel { prefix, pending },
        }
    }

    /// Generated code records UTF-8 byte offsets into the body.
    #[doc(hidden)]
    pub fn new(html: String, body_start: usize, sections: Vec<(usize, Task)>) -> Self {
        let sections = sections
            .into_iter()
            .map(|(offset, task)| (body_start + offset, task))
            .collect();
        Self {
            shell: Bytes::from(html),
            mode: Mode::Ordered {
                cursor: 0,
                sections,
            },
        }
    }
}

impl futures_core::Stream for HtmlStream {
    type Item = Result<Bytes, Infallible>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let Self { shell, mode } = self.get_mut();
        match mode {
            Mode::Parallel { prefix, pending } => {
                if let Some(first) = prefix.take() {
                    return Poll::Ready(Some(Ok(first)));
                }
                let Some((slot, html)) = ready!(Pin::new(pending).poll_next(cx)) else {
                    return Poll::Ready((!shell.is_empty()).then(|| Ok(std::mem::take(shell))));
                };
                let chunk = format!(
                    r#"<div data-perk-chunk="{slot}">{html}</div><perk-arrived hidden></perk-arrived>"#
                );
                Poll::Ready(Some(Ok(Bytes::from(chunk))))
            }
            Mode::Ordered { cursor, sections } => {
                let end = sections.front().map_or(shell.len(), |(offset, _)| *offset);
                if *cursor < end {
                    let chunk = shell.slice(*cursor..end);
                    *cursor = end;
                    return Poll::Ready(Some(Ok(chunk)));
                }
                let Some((_, task)) = sections.front_mut() else {
                    return Poll::Ready(None);
                };
                let html = ready!(task.as_mut().poll(cx));
                sections.pop_front();
                Poll::Ready(Some(Ok(Bytes::from(html))))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use futures_util::StreamExt;

    #[tokio::test]
    async fn parallel_wakes_only_the_finished_section_and_drains_the_tail_once() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let polls = Arc::new(AtomicUsize::new(0));
        let mut sends = vec![];
        let mut tasks = vec![];
        for _ in 0..8 {
            let (send, mut receive) = tokio::sync::oneshot::channel();
            sends.push(send);
            let polls = polls.clone();
            let task: Task = Box::pin(std::future::poll_fn(move |cx| {
                polls.fetch_add(1, Ordering::Relaxed);
                Pin::new(&mut receive).poll(cx).map(Result::unwrap)
            }));
            tasks.push((0, task));
        }
        let mut stream = HtmlStream::parallel("π🙂tail".into(), "π🙂".len(), tasks);
        assert_eq!(stream.next().await.unwrap().unwrap(), "π🙂");
        assert_eq!(polls.load(Ordering::Relaxed), 0);
        std::future::poll_fn(|cx| {
            assert!(stream.poll_next_unpin(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert_eq!(polls.load(Ordering::Relaxed), 8);
        for (i, send) in sends.into_iter().enumerate().rev() {
            send.send(format!("item{i}")).unwrap();
            let bytes = stream.next().await.unwrap().unwrap();
            assert!(
                std::str::from_utf8(&bytes)
                    .unwrap()
                    .contains(&format!(r#"data-perk-chunk="{i}">item{i}</div>"#))
            );
            assert_eq!(polls.load(Ordering::Relaxed), 16 - i);
        }
        assert_eq!(stream.next().await.unwrap().unwrap(), "tail");
        assert!(stream.next().await.is_none());
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn ordered_sections_keep_utf8_and_adjacent_boundaries() {
        let shell = "<body>π🙂!</body>";
        let section =
            |s: &'static str| -> BoxFut<'static, String> { Box::pin(async move { s.into() }) };
        let stream = HtmlStream::new(
            shell.into(),
            "<body>".len(),
            vec![
                ("π".len(), section("<b>one</b>")),
                ("π".len(), section("two")),
                ("π🙂".len(), section("three")),
            ],
        );
        let bytes = axum::body::to_bytes(Body::from_stream(stream), 1024)
            .await
            .unwrap();
        assert_eq!(
            std::str::from_utf8(&bytes).unwrap(),
            "<body>π<b>one</b>two🙂three!</body>"
        );
    }
}
