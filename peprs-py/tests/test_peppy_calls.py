"""`from peprs import peppy` takes peppy's calls and gives peppy's results."""

import pandas as pd

import peprs
from peprs import peppy


def test_geofetch_path():
    """The calls geofetch and pepdbagent make on one project."""
    samples = pd.DataFrame(
        {
            "sample_name": ["a", "b"],
            "code": ["007", None],
            "reads": [["r1", "r2"], "r3"],
        }
    )
    runs = pd.DataFrame({"sample_name": ["a", "a"], "SRR": ["S1", None]})
    config = {"pep_version": "2.1.0", "experiment_metadata": {"series_title": "T"}}

    project = peppy.Project().from_pandas(samples, [runs], config)
    project.description = "A title"
    project.name = "gse1"
    assert isinstance(project, peppy.Project)
    assert isinstance(project, peprs.Project)
    assert [s.sample_name for s in project.samples] == ["a", "b"]
    assert project.samples[0].SRR == ["S1"]

    rows = [
        {"sample_name": "a", "code": "007", "reads": ["r1", "r2"]},
        {"sample_name": "b", "code": "", "reads": "r3"},
    ]
    run_rows = [{"sample_name": "a", "SRR": "S1"}, {"sample_name": "a", "SRR": ""}]
    config = {**config, "description": "A title", "name": "gse1"}
    assert project.to_dict(raw=True, by_sample=True) == {
        "config": config,
        "samples": rows,
        "subsamples": [run_rows],
    }
    assert project.to_dict(extended=True, orient="records") == {
        "_config": config,
        "_sample_dict": rows,
        "_subsample_list": [run_rows],
    }


def test_old_dictionary_round_trip():
    pep = {
        "_config": {"pep_version": "2.1.0", "name": "n", "description": "d"},
        "_sample_dict": [{"sample_name": "a", "code": "007"}],
        "_subsample_list": None,
    }
    project = peppy.Project.from_dict(pep)
    assert project.to_dict(extended=True, orient="records") == pep
    assert project.to_dict() == {
        "project": pep["_config"],
        "samples": pep["_sample_dict"],
    }


def test_project_from_config(tmp_path):
    (tmp_path / "samples.csv").write_text(
        "sample_name,code,file\na,007,s\nb,,s\nc,010,s\n"
    )
    (tmp_path / "x.txt").touch()
    config = tmp_path / "config.yaml"
    config.write_text(
        "sample_table: samples.csv\n"
        "project_modifiers:\n"
        "  amend:\n"
        "    alt:\n"
        "      sample_modifiers:\n"
        "        derive:\n"
        "          attributes: [file]\n"
        f"          sources: {{s: '{tmp_path}/*.txt'}}\n"
    )
    project = peppy.Project(cfg=str(config), amendments="alt")
    assert [s.sample_name for s in project.samples[1:]] == ["b", "c"]
    table = project.sample_table
    assert table.loc["a", "code"] == "007"
    assert table.loc["b", "code"] == ""
    assert table.loc["c", "file"] == str(tmp_path / "x.txt")
    assert project.to_dict(extended=True)["_sample_dict"]["code"]["a"] == "007"


def test_empty_project():
    project = peppy.Project()
    assert project.samples == []
    assert project.sample_table.empty
