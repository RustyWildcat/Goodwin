use super::*;

fn problem(status: u16, error: &str) -> HttpResponse {
    HttpResponse::json(status, json!({"error": error}))
}

impl Memory {
    fn list(&self, subject: Subject) -> HttpResponse {
        HttpResponse::json(
            200,
            json!({
                "facts": self.facts.profile(subject).iter().rev().collect::<Vec<_>>(),
                "limit": PER_SUBJECT,
            }),
        )
    }

    pub(super) fn panel(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let Some(path) = request.path.strip_prefix("/facts/") else {
            return Ok(problem(404, "not_found"));
        };
        let (name, key) = path
            .split_once('/')
            .map_or((path, None), |(s, k)| (s, Some(k)));
        let Some(subject) = Subject::parse(name) else {
            return Ok(problem(404, "not_found"));
        };
        if request.method == "GET" && key.is_none() {
            return Ok(self.list(subject));
        }
        let Some(key) = key.filter(|k| valid_key(k)) else {
            return Ok(problem(404, "not_found"));
        };
        let next = match request.method.as_str() {
            "PUT" => {
                let Some(fact) = Fact::from_arguments(key, &request.body) else {
                    return Ok(problem(400, "invalid_fact"));
                };
                Some(fact)
            }
            "DELETE" => None,
            _ => return Ok(problem(404, "not_found")),
        };
        // The panel sends the record the person actually saw. A voice turn or
        // another browser may have changed it while the editor was open.
        let Some(previous) = request.body.get("previous") else {
            return Ok(problem(400, "missing_previous"));
        };
        let current = self.facts.profile(subject).iter().find(|f| f.key == key);
        if current == next.as_ref() {
            return Ok(self.list(subject));
        }
        if &serde_json::to_value(current)? != previous {
            return Ok(problem(409, "fact_changed"));
        }
        let result = self.change(subject, key, next)?;
        if let Some(error) = result["error"].as_str() {
            return Ok(problem(409, error));
        }
        Ok(self.list(subject))
    }
}
