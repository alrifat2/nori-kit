use nori_platform_macos::pdf::PdfFile;

use super::*;
use crate::test_folder::TestFolder;

fn folder() -> TestFolder {
    TestFolder::with(&[("agreement.pdf", "a.pdf"), ("scan.pdf", "b.pdf")])
}

#[test]
fn every_page_becomes_its_own_pdf() {
    let folder = folder();
    let tool = SplitPdfs::default();
    let plan = tool.plan(&folder.paths(&["b.pdf", "a.pdf"])).unwrap();
    assert_eq!(plan.summary, "4 pages split");
    assert_eq!(folder.names().len(), 2);
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    let expected = [
        "a Split Pages/a page 1.pdf",
        "a Split Pages/a page 2.pdf",
        "a Split Pages/a page 3.pdf",
        "a Split Pages/a page 4.pdf",
    ];
    assert_eq!(folder.names(), ["a Split Pages", "a.pdf", "b.pdf"]);
    assert_eq!(outcome.outputs, folder.paths(&expected));
    let second = PdfFile::open(&outcome.outputs[1]).unwrap();
    assert_eq!(second.page_count(), 1);
    assert!(second.text(0).unwrap().starts_with("Contact details"));
}

#[test]
fn each_pdf_and_each_split_gets_its_own_folder() {
    let folder = TestFolder::with(&[("agreement.pdf", "v1.2.pdf"), ("agreement.pdf", "b.pdf")]);
    let tool = SplitPdfs::default();
    let inputs = folder.paths(&["v1.2.pdf", "b.pdf"]);
    let plan = tool.plan(&inputs).unwrap();
    for _ in 0..2 {
        let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
        assert_eq!(outcome.outputs.len(), 8);
        assert!(outcome.outputs.iter().all(|output| output.is_file()));
    }
    assert_eq!(
        folder.names(),
        [
            "b Split Pages",
            "b Split Pages 2",
            "b.pdf",
            "v1.2 Split Pages",
            "v1.2 Split Pages 2",
            "v1.2.pdf",
        ]
    );
    let again = tool.plan(&inputs).unwrap();
    assert_eq!(
        [again.files[0].output.clone()],
        folder.paths(&["v1.2 Split Pages 3/v1.2 page 1.pdf"])[..]
    );
}

#[test]
fn an_edited_arrangement_is_split_as_shown() {
    let folder = folder();
    let page = |page, turns| PlacedPage { page, turns };
    let tool = SplitPdfs {
        chosen: Some(vec![page(3, 1), page(0, 0)]),
    };
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    let outcome = tool.run(&plan, &|_| {}, &CancelToken::default()).unwrap();
    assert_eq!(outcome.outputs.len(), 2);
    let first = PdfFile::open(&outcome.outputs[0]).unwrap();
    assert!(first.text(0).unwrap().starts_with("Last page"));
    assert_eq!(first.page_points(0).unwrap(), (792.0, 612.0));
    assert!(tool.plan(&folder.paths(&["a.pdf", "b.pdf"])).is_err());
}

#[test]
fn single_pages_are_reported_and_cancelling_leaves_nothing() {
    let folder = folder();
    let tool = SplitPdfs::default();
    let single = tool.plan(&folder.paths(&["b.pdf"]));
    assert_eq!(single.err().unwrap().to_string(), "Only 1 page");
    assert!(matches!(tool.plan(&[]), Err(ToolError::NoInputs)));
    let plan = tool.plan(&folder.paths(&["a.pdf"])).unwrap();
    let cancel = CancelToken::default();
    let stop = |_: f32| cancel.cancel();
    assert!(matches!(
        tool.run(&plan, &stop, &cancel),
        Err(ToolError::Cancelled)
    ));
    assert_eq!(folder.names(), ["a.pdf", "b.pdf"]);
}
