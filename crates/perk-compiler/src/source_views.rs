//! DataSource feedback belongs to the requesting page. Pending and failure
//! have no resolved binding. The empty branch runs in the ordinary data scope.
use super::*;

#[derive(Debug, Clone, Default)]
pub struct SourceViews {
    pub poll: Option<u32>,
    pub debounce: Option<u32>,
    pub interval: Option<Expr>,
    pub alias: Option<String>,
    pub instance: Option<String>,
    pub hide_stale: bool,
    pub status: Option<String>,
    pub stream: bool,
    pub parallel: bool,
    pub depends: Vec<String>,
    pub pending: Option<Vec<Node>>,
    pub failure: Option<Vec<Node>>,
}

fn static_markup(nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match n {
        Node::Text(_) => true,
        Node::Element(e) => {
            !matches!(e.tag.as_str(), "form" | "head" | "html" | "body")
                && e.attrs.iter().all(|a| {
                    matches!(a.value, AttrValue::Static(_) | AttrValue::Bare)
                        && !a.name.contains(':')
                })
                && static_markup(&e.children)
        }
        _ => false,
    })
}

impl SourceViews {
    pub(super) fn extract(
        &mut self,
        nodes: Vec<Node>,
        load: Load,
        bind: &str,
        empty_when: Option<Expr>,
        id: usize,
        pos: usize,
    ) -> Result<Vec<Node>, Diag> {
        let mut body = Vec::new();
        let mut empty = None;
        for node in nodes {
            let slot = match &node {
                Node::Element(e) if e.tag == "template" => e.attrs.iter().find_map(|a| {
                    if a.name == "slot"
                        && let AttrValue::Static(name) = &a.value
                    {
                        Some(name.as_str())
                    } else {
                        None
                    }
                }),
                _ => None,
            };
            let target = match slot {
                Some("pending") => &mut self.pending,
                Some("failure") => &mut self.failure,
                Some("empty") => &mut empty,
                _ => {
                    body.push(node);
                    continue;
                }
            };
            let is_failure = slot == Some("failure");
            let Node::Element(e) = node else {
                unreachable!()
            };
            if self.stream && !is_failure {
                return Err(Diag::new(e.pos, "streamed sources only support a failure template"));
            }
            if !self.stream && load != Load::Client {
                return Err(Diag::new(
                    e.pos,
                    "source feedback templates require load=\"client\"",
                ));
            }
            if target.is_some() || e.attrs.len() != 1 {
                return Err(Diag::new(
                    e.pos,
                    "use one <template slot=\"…\"> per source state, with no other attributes",
                ));
            }
            if !static_markup(&e.children) {
                return Err(Diag::new(
                    e.pos,
                    "source feedback templates accept static HTML only",
                ));
            }
            *target = Some(e.children);
        }
        if self.stream {
            if !self.depends.is_empty() {
                return Err(Diag::new(pos, "streamed sources cannot be refreshed from the browser"));
            }
            if self.failure.as_ref().is_none_or(|nodes| nodes.iter().all(|n| matches!(n, Node::Text(t) if t.trim().is_empty()))) {
                return Err(Diag::new(pos, "a streamed source needs a nonempty <template slot=\"failure\"> fallback"));
            }
        }
        match (empty_when, empty) {
            (None, None) => Ok(body),
            (
                Some(Expr::Path {
                    root,
                    mut segs,
                    pos,
                }),
                Some(nodes),
            ) if root == bind => {
                segs.push("length".into());
                let count = Expr::Path { root, segs, pos };
                Ok(vec![Node::If {
                    id,
                    arm_positions: vec![pos; 2],
                    branches: vec![(count, body)],
                    els: Some(nodes),
                }])
            }
            _ => Err(Diag::new(
                pos,
                format!("pair emptyWhen={{{bind}.items}} with <template slot=\"empty\">"),
            )),
        }
    }
}
