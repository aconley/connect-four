"""What all the settings that are read from files have in common."""

from pydantic import BaseModel, ConfigDict


class StrictSettings(BaseModel):
    """Settings that can't be changed, and that refuse names that they don't have."""

    # Unknown names are errors, so that a misspelled setting is not just ignored.
    model_config = ConfigDict(extra="forbid", frozen=True)
