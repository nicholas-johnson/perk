use axum::extract::State;
use std::sync::{Arc, atomic::Ordering};

pub async fn get(State(state): State<Arc<crate::AppState>>) -> String {
    state.0.load(Ordering::Relaxed).to_string()
}

pub async fn post(State(state): State<Arc<crate::AppState>>) -> String {
    (state.0.fetch_add(1, Ordering::Relaxed) + 1).to_string()
}
