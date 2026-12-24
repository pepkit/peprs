"""Projects and samples survive `pickle` and `copy`, as they do in peppy."""

import copy
import pickle

import pytest

import peprs
from peprs import peppy

CONFIG = """
sample_table: samples.csv
subsample_table: reads.csv
sample_modifiers:
  append: {tools: [bwa]}
project_modifiers:
  amend:
    other: {sample_table: other.csv}
"""


@pytest.fixture
def config(tmp_path):
    (tmp_path / "samples.csv").write_text("sample_name,read\n001,own\n002,own\n")
    (tmp_path / "other.csv").write_text("sample_name\nzebra\n")
    (tmp_path / "reads.csv").write_text("sample_name,read\n001,r1\n")
    (tmp_path / "config.yaml").write_text(CONFIG)
    return tmp_path / "config.yaml"


@pytest.mark.parametrize("project_class", [peprs.Project, peppy.Project])
@pytest.mark.parametrize("clone", [lambda x: pickle.loads(pickle.dumps(x)), copy.deepcopy])
def test_project(config, project_class, clone):
    project = project_class(config)
    project.name = "frogs"
    twin = clone(project)

    assert type(twin) is project_class
    assert twin == project
    assert twin.to_dict() == project.to_dict()
    assert twin.to_dict(raw=True) == project.to_dict(raw=True)
    assert twin.get_sample("002").to_dict() == project.get_sample("002").to_dict()

    # the copy is separate and still works as a project
    twin.name = "toads"
    assert project.name == "frogs"
    twin.reprocess()
    assert twin == project
    twin.activate_amendments(["other"])
    assert [sample["sample_name"] for sample in twin.samples] == ["zebra"]


class PipelineProject(peppy.Project):
    """A subclass with its own arguments, as looper has."""

    def __init__(self, pipeline, cfg=None, **kwargs):
        super().__init__(cfg=cfg)
        self.pipeline = pipeline


def test_subclass_with_its_own_arguments(config):
    project = PipelineProject("atac", cfg=config, extra=1)
    assert [sample["sample_name"] for sample in project.samples] == ["001", "002"]
    twin = pickle.loads(pickle.dumps(project))
    assert twin == project
    assert twin.pipeline == "atac"


def test_sample(config):
    sample = peprs.Project(config).get_sample("001")
    for twin in (pickle.loads(pickle.dumps(sample)), copy.deepcopy(sample)):
        assert type(twin) is peprs.Sample
        assert twin.to_dict() == sample.to_dict()
