"""`typed=False` gives the sample values peppy gives."""

import pytest

import peprs

CONFIG = """
sample_table: samples.csv
sample_modifiers:
  derive:
    attributes: [file]
    sources: {{s: '{source}'}}
"""


@pytest.fixture
def write_pep(tmp_path):
    def write(source):
        (tmp_path / "samples.csv").write_text(
            "sample_name,code,flag,note,file\n001,007,TRUE,,s\n002,010,FALSE,x,s\n"
        )
        (tmp_path / "config.yaml").write_text(CONFIG.format(source=source))
        return tmp_path / "config.yaml"

    return write


def test_untyped_values(write_pep):
    project = peprs.Project(write_pep("/data/{code}.fq"), typed=False)
    first = {
        "sample_name": "001",
        "code": "007",
        "flag": "TRUE",
        "note": "",
        "file": "/data/007.fq",
    }
    assert project.to_dict()["samples"][0] == first
    assert next(iter(project.samples)).to_dict() == first
    assert project.get_sample("001").to_dict() == first
    assert project.sample_table["code"].tolist() == ["007", "010"]


def test_mixed_column_round_trip():
    """A column of lists and single values, and one that starts after row 100."""
    samples = [{"sample_name": str(i), "reads": f"r{i}"} for i in range(150)]
    samples[1]["reads"] = ["a", "b"]
    samples[149]["late"] = "x"
    pep = {"config": {}, "samples": samples}

    untyped = peprs.Project.from_dict(pep, typed=False)
    assert untyped.to_dict(raw=True)["samples"] == samples
    assert untyped.to_dict()["samples"] == samples

    typed = peprs.Project.from_dict(pep).to_dict()["samples"]
    assert [typed[i]["reads"] for i in (0, 1)] == [["r0"], ["a", "b"]]
    assert typed[149]["late"] == "x"


def test_lists_of_one_item():
    """A list stays a list, except in a column that also holds single values."""
    samples = [
        {"sample_name": "a", "reads": ["x"], "mixed": ["x", "y"]},
        {"sample_name": "b", "reads": ["y", "z"], "mixed": "x"},
    ]
    project = peprs.Project.from_dict({"config": {}, "samples": samples}, typed=False)
    assert project.to_dict()["samples"] == samples
    assert project.to_dict(raw=True)["samples"] == samples


def test_duplicate_runs_in_order():
    samples = [
        {"sample_name": "s1", "a": ["1", "2"], "b": "old"},
        {"sample_name": "s2", "a": "3", "b": "old"},
    ]
    config = {"sample_modifiers": {"duplicate": {"b": "z", "a": "b"}}}
    pep = {"config": config, "samples": samples}
    rows = peprs.Project.from_dict(pep, typed=False).to_dict()["samples"]
    assert [row["z"] for row in rows] == ["old", "old"]
    assert [row["b"] for row in rows] == [["1", "2"], "3"]


def test_numeric_sample_names(tmp_path):
    table = tmp_path / "samples.tsv"
    table.write_text("sample_name\tlane\n1\t3\n2\t4\n")
    from_rows = {"config": {}, "samples": [{"sample_name": 1, "lane": 3}]}
    for project in (peprs.Project(table), peprs.Project.from_dict(from_rows)):
        assert project.get_sample("1").to_dict() == {"sample_name": "1", "lane": 3}
        assert project.to_pandas().loc["1", "lane"] == 3
