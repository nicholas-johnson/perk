//! Ordered or parallel, pull-driven HTML. A pending resolver belongs to the HTTP body,
//! so dropping the body cancels the resolver without any background tasks.
use crate::BoxFut;
use axum::body::Bytes;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

pub struct HtmlStream {
    parallel: bool,
    shell: Bytes,
    cursor: usize,
    sections: VecDeque<(usize, BoxFut<'static, String>)>,
}

impl HtmlStream {
    /// Emit the shell, each ready fragment, then the payload and closing tags.
    #[doc(hidden)]
    pub fn parallel(
        html: String,
        tail: usize,
        sections: Vec<(usize, BoxFut<'static, String>)>,
    ) -> Self {
        Self {
            parallel: true,
            shell: Bytes::from(html),
            cursor: tail,
            sections: sections
                .into_iter()
                .map(|(_, task)| task)
                .enumerate()
                .collect(),
        }
    }

    /// Generated code records UTF-8 byte offsets into the body. No placeholder
    /// in the document can accidentally match text supplied by a user.
    #[doc(hidden)]
    pub fn new(
        html: String,
        body_start: usize,
        sections: Vec<(usize, BoxFut<'static, String>)>,
    ) -> Self {
        Self {
            parallel: false,
            shell: Bytes::from(html),
            cursor: 0,
            sections: sections
                .into_iter()
                .map(|(offset, task)| (body_start + offset, task))
                .collect(),
        }
    }
}

impl futures_core::Stream for HtmlStream {
    type Item = Result<Bytes, Infallible>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let state = self.get_mut();
        if state.parallel {
            if state.cursor != 0 {
                return Poll::Ready(Some(Ok(state
                    .shell
                    .split_to(std::mem::take(&mut state.cursor)))));
            }
            if state.sections.is_empty() {
                return Poll::Ready(
                    (!state.shell.is_empty()).then(|| Ok(std::mem::take(&mut state.shell))),
                );
            }
            for (index, (slot, task)) in state.sections.iter_mut().enumerate() {
                if let Poll::Ready(html) = task.as_mut().poll(cx) {
                    let chunk = format!(
                        r#"<div data-perk-chunk="{slot}">{html}</div><perk-arrived hidden></perk-arrived>"#
                    );
                    state.sections.remove(index);
                    return Poll::Ready(Some(Ok(Bytes::from(chunk))));
                }
            }
            return Poll::Pending;
        }
        let end = state
            .sections
            .front()
            .map_or(state.shell.len(), |(offset, _)| *offset);
        if state.cursor < end {
            let chunk = state.shell.slice(state.cursor..end);
            state.cursor = end;
            return Poll::Ready(Some(Ok(chunk)));
        }
        let Some((_, task)) = state.sections.front_mut() else {
            return Poll::Ready(None);
        };
        let html = ready!(task.as_mut().poll(cx));
        state.sections.pop_front();
        Poll::Ready(Some(Ok(Bytes::from(html))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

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
