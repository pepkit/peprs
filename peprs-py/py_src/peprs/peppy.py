"""Peppy's ``Project`` on top of peprs: use ``from peprs import peppy`` in place of
``import peppy``.

It takes peppy's arguments and gives peppy's sample values. It is a subclass of
``peprs.Project``, so code that expects one of those accepts it. Like peppy, it expands
wildcards in derived paths, so do not use it for PEPs you do not trust.
"""

from importlib.metadata import version

import peprs
from peprs import Sample  # noqa: F401

__version__ = version("peprs")

# peppy's names for the parts of a project dictionary, and the peprs names
_KEYS = {
    "_config": "config",
    "_sample_dict": "samples",
    "_subsample_list": "subsamples",
}


def _as_list(value):
    return [value] if isinstance(value, str) else value


def _rows(table):
    """The rows of a sample table, with missing cells as empty text."""
    import pandas as pd

    df = pd.DataFrame(table)
    return df.astype(object).where(df.notna(), "").to_dict("records")


class Project(peprs.Project):
    # The project is loaded in __init__, as in peppy, so that a subclass can take its own
    # arguments and pass peppy's on to super().__init__().
    def __new__(cls, *args, **kwargs):
        return super().__new__(cls, typed=False, expand_globs=True)

    def __init__(
        self,
        cfg=None,
        amendments=None,
        sample_table_index=None,
        subsample_table_index=None,
    ):
        if cfg is None:
            return
        loaded = peprs.Project(
            cfg,
            _as_list(amendments),
            sample_table_index,
            _as_list(subsample_table_index),
            typed=False,
            expand_globs=True,
        )
        self.__setstate__(loaded.__getstate__())

    @classmethod
    def from_dict(cls, pep_dictionary):
        """Create a project from ``to_dict(extended=True)`` or ``to_dict(raw=True)``."""
        pep = {_KEYS.get(key, key): value for key, value in pep_dictionary.items()}
        pep["samples"] = _rows(pep["samples"])
        pep["subsamples"] = [_rows(sub) for sub in pep.get("subsamples") or []] or None
        return super().from_dict(pep, typed=False, expand_globs=True)

    @classmethod
    def from_pandas(cls, samples_df, sub_samples_df=None, config=None):
        return cls.from_dict(
            {
                "config": config or {},
                "samples": samples_df,
                "subsamples": sub_samples_df,
            }
        )

    def to_dict(self, extended=False, orient="dict", *, raw=False, by_sample=True):
        """Peppy's dictionary, or with ``raw=True`` the one ``peprs.Project`` gives."""
        if raw:
            return super().to_dict(raw=True, by_sample=by_sample)
        pep = super().to_dict(raw=True)
        if not extended:
            return {"project": pep["config"], **super().to_dict()}

        import pandas as pd

        samples = pd.DataFrame(pep["samples"])
        names = samples.get(self.sample_name_colname)
        if names is not None and names.is_unique:
            samples.index = names
        return {
            "_sample_dict": samples.to_dict(orient),
            "_config": pep["config"],
            "_subsample_list": [
                pd.DataFrame(sub).to_dict(orient) for sub in pep.get("subsamples", [])
            ]
            or None,
        }

    @property
    def samples(self):
        return list(super().samples)

    @property
    def sample_table(self):
        import pandas as pd

        df = pd.DataFrame(super().to_dict()["samples"])
        if self.sample_name_colname in df.columns:
            df = df.set_index(self.sample_name_colname, drop=False)
        return df
