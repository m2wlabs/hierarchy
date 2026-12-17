//! Agent capability tiers. `Leader >= Reviewer >= Specialist >= Worker`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Worker,
    Specialist,
    Reviewer,
    Leader,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Worker => "worker",
            Tier::Specialist => "specialist",
            Tier::Reviewer => "reviewer",
            Tier::Leader => "leader",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Tier::Worker => 0,
            Tier::Specialist => 1,
            Tier::Reviewer => 2,
            Tier::Leader => 3,
        }
    }

    /// Whether an agent of this tier satisfies `required`.
    pub fn meets(self, required: Tier) -> bool {
        self.rank() >= required.rank()
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Tier {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "worker" => Ok(Tier::Worker),
            "specialist" => Ok(Tier::Specialist),
            "reviewer" => Ok(Tier::Reviewer),
            "leader" => Ok(Tier::Leader),
            other => Err(format!("unknown tier '{other}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_is_leader_highest() {
        assert!(Tier::Leader.meets(Tier::Worker));
        assert!(Tier::Reviewer.meets(Tier::Specialist));
        assert!(!Tier::Worker.meets(Tier::Reviewer));
        assert!(Tier::Worker >= Tier::Worker);
    }

    #[test]
    fn parses_known_values() {
        assert_eq!("worker".parse::<Tier>().unwrap(), Tier::Worker);
        assert_eq!("leader".parse::<Tier>().unwrap(), Tier::Leader);
        assert!("intern".parse::<Tier>().is_err());
    }
}
