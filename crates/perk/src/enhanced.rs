//! Explicitly negotiated browser form results. The native protocol is separate.
use super::{Body, Error, HashMap, Outcome, Redirect, Response, StatusCode, apply_cookies, header};

#[derive(serde::Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ResultBody<'a> {
    Success,
    Redirect {
        location: String,
    },
    Failure {
        errors: HashMap<String, String>,
        values: HashMap<String, String>,
    },
    Expired {
        location: &'a str,
    },
    Error {
        message: &'a str,
    },
}

pub(super) fn respond(
    result: Result<Outcome, Error>,
    mut fields: HashMap<String, String>,
    login_path: &str,
    cookies: Vec<String>,
) -> Response<Body> {
    let (status, body) = match result {
        // Never retain the page's old session data after a cookie rotation.
        Ok(Outcome::Success(_)) if cookies.is_empty() => (StatusCode::OK, ResultBody::Success),
        Ok(Outcome::Redirect(Redirect(location)) | Outcome::Success(Redirect(location))) => {
            (StatusCode::OK, ResultBody::Redirect { location })
        }
        Ok(Outcome::Invalid(invalid)) => {
            fields.remove("_csrf");
            (
                StatusCode::BAD_REQUEST,
                ResultBody::Failure {
                    errors: invalid.errors.into_iter().collect(),
                    values: fields,
                },
            )
        }
        Err(Error::Unauthorized) => (
            StatusCode::UNAUTHORIZED,
            ResultBody::Expired {
                location: login_path,
            },
        ),
        Err(ref e) => {
            if matches!(e, Error::Upstream(_) | Error::Internal(_)) {
                eprintln!("perk: {e}");
            }
            (
                StatusCode::from_u16(e.status()).unwrap(),
                ResultBody::Error {
                    message: e.public_message(),
                },
            )
        }
    };
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store");
    apply_cookies(response, cookies)
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}
