//! The name of a channel, as `orders.:id`, and what a name that the browser asks has in it.

/// The biggest name of a channel, as in Pusher.
const LONGEST: usize = 164;

/// The parameters of a name, in their order, as `id` and `7`.
pub(crate) type Params = Vec<(String, String)>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Fixed(String),
    Param(String),
}

/// The name of a channel with its parameters, whose parts have a dot between them.
#[derive(Debug, Clone)]
pub(crate) struct Pattern {
    text: String,
    parts: Vec<Part>,
}

impl Pattern {
    pub(crate) fn new(text: &str) -> Self {
        let parts = text
            .split('.')
            .map(|part| match part.strip_prefix(':') {
                Some(name) => Part::Param(name.to_string()),
                None => Part::Fixed(part.to_string()),
            })
            .collect();

        Self {
            text: text.to_string(),
            parts,
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// The path of the route that lets someone in, as `orders/:id`.
    pub(crate) fn path(&self) -> String {
        self.text.replace('.', "/")
    }

    /// The parameters that a name has, or `None` when it is of another channel.
    pub(crate) fn read(&self, name: &str) -> Option<Params> {
        let mut params = Vec::new();
        let mut values = name.split('.');

        for part in &self.parts {
            let value = values.next().filter(|value| !value.is_empty())?;

            match part {
                Part::Fixed(fixed) if fixed != value => return None,
                Part::Fixed(_) => {}
                Part::Param(param) => params.push((param.clone(), value.to_string())),
            }
        }

        values.next().is_none().then_some(params)
    }

    /// The name with these parameters, or `None` when one is missing or has a dot.
    pub(crate) fn fill(&self, value_of: impl Fn(&str) -> Option<String>) -> Option<String> {
        let mut parts = Vec::with_capacity(self.parts.len());

        for part in &self.parts {
            parts.push(match part {
                Part::Fixed(fixed) => fixed.clone(),
                Part::Param(param) => value_of(param).filter(|value| !value.contains('.'))?,
            });
        }

        Some(parts.join(".")).filter(|name| is_name(name))
    }

    /// Which parts are fixed. The bigger one wins, as `orders.new` over `orders.:id`, which
    /// is what the router does with the paths.
    pub(crate) fn weight(&self) -> Vec<bool> {
        self.parts
            .iter()
            .map(|part| matches!(part, Part::Fixed(_)))
            .collect()
    }
}

/// Tell if a text may be the name of a channel, with the letters of Pusher.
pub(crate) fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= LONGEST
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-=@,.;".contains(&byte))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_its_parameters() {
        let pattern = Pattern::new("teams.:team.orders.:id");
        let params = pattern.read("teams.3.orders.7").unwrap();

        assert_eq!(params[0], ("team".to_string(), "3".to_string()));
        assert_eq!(params[1], ("id".to_string(), "7".to_string()));

        for other in [
            "teams.3.orders",
            "teams.3.orders.7.8",
            "teams..orders.7",
            "a.3.orders.7",
        ] {
            assert_eq!(pattern.read(other), None, "{other}");
        }
    }

    #[test]
    fn a_parameter_cannot_reach_another_channel() {
        let pattern = Pattern::new("orders.:id");

        assert_eq!(pattern.fill(|_| Some("7".into())).unwrap(), "orders.7");

        for wrong in ["7.items", "", "7 8", "a:b", "é"] {
            let name = pattern.fill(|_| Some(wrong.to_string()));

            assert!(
                name.is_none_or(|name| pattern.read(&name).is_none()),
                "{wrong}"
            );
        }
    }
}
