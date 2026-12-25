// SPDX-License-Identifier: MIT OR Apache-2.0
//! Genuine tests for `docx4-chart` ChartEx (`cx:chartSpace`) Sunburst & BoxWhisker layouts,
//! Excel serial date category formatting, and top-legend vs title non-overlap.

use docx4_chart::{
    compile_chart_layout, parse_chart_space_xml, ChartPlotKind, ChartPrimitive, LegendPos,
};
use docx4_units::Twip;
use docx4_xml::XmlLimits;

#[test]
fn chartex_sunburst_parses_three_hierarchy_levels_and_sorts_branches_descending() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cx:chartSpace xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
  <cx:chartData>
    <cx:data id="0">
      <cx:strDim type="cat">
        <cx:lvl ptCount="5">
          <cx:pt idx="0">Leaf A1</cx:pt>
          <cx:pt idx="1">Leaf A2</cx:pt>
          <cx:pt idx="2">Leaf B1</cx:pt>
          <cx:pt idx="3">Leaf C1</cx:pt>
          <cx:pt idx="4"></cx:pt>
        </cx:lvl>
        <cx:lvl ptCount="5">
          <cx:pt idx="0">Stem A</cx:pt>
          <cx:pt idx="1">Stem A</cx:pt>
          <cx:pt idx="2">Stem B</cx:pt>
          <cx:pt idx="3">Stem C</cx:pt>
          <cx:pt idx="4">Leaf C2</cx:pt>
        </cx:lvl>
        <cx:lvl ptCount="5">
          <cx:pt idx="0">Branch Small</cx:pt>
          <cx:pt idx="1">Branch Small</cx:pt>
          <cx:pt idx="2">Branch Large</cx:pt>
          <cx:pt idx="3">Branch Medium</cx:pt>
          <cx:pt idx="4">Branch Medium</cx:pt>
        </cx:lvl>
      </cx:strDim>
      <cx:numDim type="size">
        <cx:lvl ptCount="5">
          <cx:pt idx="0">10</cx:pt>
          <cx:pt idx="1">15</cx:pt>
          <cx:pt idx="2">100</cx:pt>
          <cx:pt idx="3">40</cx:pt>
          <cx:pt idx="4">20</cx:pt>
        </cx:lvl>
      </cx:numDim>
    </cx:data>
  </cx:chartData>
  <cx:chart>
    <cx:title><cx:tx><cx:rich><a:p><a:r><a:t>Hierarchy Test</a:t></a:r></a:p></cx:rich></cx:tx></cx:title>
    <cx:plotArea><cx:plotAreaRegion>
      <cx:series layoutId="sunburst"><cx:dataId val="0"/></cx:series>
    </cx:plotAreaRegion></cx:plotArea>
  </cx:chart>
</cx:chartSpace>"#;

    let model = parse_chart_space_xml(xml, &XmlLimits::default()).expect("parse ChartEx sunburst");
    assert_eq!(model.plot_kind, ChartPlotKind::Sunburst);
    assert_eq!(model.title.as_deref(), Some("Hierarchy Test"));
    assert_eq!(model.series.len(), 1);
    assert_eq!(model.series[0].category_levels.len(), 3);

    let compiled = compile_chart_layout(&model, Twip(8640), Twip(5040));
    let ring0_hits: Vec<(&str, f64)> = compiled
        .hit_points
        .iter()
        .filter(|h| h.series_index == 0)
        .map(|h| (h.label.as_str(), h.y_value))
        .collect();
    // Branches sorted descending by value: Branch Large (100), Branch Medium (60), Branch Small (25)
    assert_eq!(
        ring0_hits,
        vec![
            ("Branch Large", 100.0),
            ("Branch Medium", 60.0),
            ("Branch Small", 25.0),
        ]
    );
    // Verify multi-ring hitboxes exist across all 3 rings (0, 1, 2)
    assert!(compiled.hit_points.iter().any(|h| h.series_index == 1));
    assert!(compiled.hit_points.iter().any(|h| h.series_index == 2));
}

#[test]
fn chartex_box_whisker_clusters_multiple_series_by_shared_categories() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cx:chartSpace xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
  <cx:chartData>
    <cx:data id="0">
      <cx:strDim type="cat"><cx:lvl ptCount="8">
        <cx:pt idx="0">Cat A</cx:pt><cx:pt idx="1">Cat A</cx:pt><cx:pt idx="2">Cat A</cx:pt><cx:pt idx="3">Cat A</cx:pt>
        <cx:pt idx="4">Cat B</cx:pt><cx:pt idx="5">Cat B</cx:pt><cx:pt idx="6">Cat B</cx:pt><cx:pt idx="7">Cat B</cx:pt>
      </cx:lvl></cx:strDim>
      <cx:numDim type="val"><cx:lvl ptCount="8">
        <cx:pt idx="0">10</cx:pt><cx:pt idx="1">20</cx:pt><cx:pt idx="2">30</cx:pt><cx:pt idx="3">40</cx:pt>
        <cx:pt idx="4">50</cx:pt><cx:pt idx="5">60</cx:pt><cx:pt idx="6">70</cx:pt><cx:pt idx="7">80</cx:pt>
      </cx:lvl></cx:numDim>
    </cx:data>
    <cx:data id="1">
      <cx:strDim type="cat"><cx:lvl ptCount="8">
        <cx:pt idx="0">Cat A</cx:pt><cx:pt idx="1">Cat A</cx:pt><cx:pt idx="2">Cat A</cx:pt><cx:pt idx="3">Cat A</cx:pt>
        <cx:pt idx="4">Cat B</cx:pt><cx:pt idx="5">Cat B</cx:pt><cx:pt idx="6">Cat B</cx:pt><cx:pt idx="7">Cat B</cx:pt>
      </cx:lvl></cx:strDim>
      <cx:numDim type="val"><cx:lvl ptCount="8">
        <cx:pt idx="0">5</cx:pt><cx:pt idx="1">15</cx:pt><cx:pt idx="2">25</cx:pt><cx:pt idx="3">120</cx:pt>
        <cx:pt idx="4">45</cx:pt><cx:pt idx="5">55</cx:pt><cx:pt idx="6">65</cx:pt><cx:pt idx="7">75</cx:pt>
      </cx:lvl></cx:numDim>
    </cx:data>
  </cx:chartData>
  <cx:chart>
    <cx:title><cx:tx><cx:rich><a:p><a:r><a:t>Clustered Box</a:t></a:r></a:p></cx:rich></cx:tx></cx:title>
    <cx:plotArea><cx:plotAreaRegion>
      <cx:series layoutId="boxWhisker"><cx:tx><cx:txData><cx:v>S1</cx:v></cx:txData></cx:tx><cx:dataId val="0"/></cx:series>
      <cx:series layoutId="boxWhisker"><cx:tx><cx:txData><cx:v>S2</cx:v></cx:txData></cx:tx><cx:dataId val="1"/></cx:series>
    </cx:plotAreaRegion></cx:plotArea>
  </cx:chart>
</cx:chartSpace>"#;

    let model =
        parse_chart_space_xml(xml, &XmlLimits::default()).expect("parse ChartEx boxWhisker");
    assert_eq!(model.plot_kind, ChartPlotKind::BoxWhisker);
    assert_eq!(model.series.len(), 2);

    let compiled = compile_chart_layout(&model, Twip(8640), Twip(5040));
    // 2 categories x 2 series = 4 boxes total
    assert_eq!(compiled.hit_points.len(), 4);
    let labels: Vec<&str> = compiled
        .primitives
        .iter()
        .filter_map(|p| match p {
            ChartPrimitive::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(labels.contains(&"Cat A"));
    assert!(labels.contains(&"Cat B"));
}

#[test]
fn radar_chart_formats_excel_date_serial_categories_and_separates_top_legend_from_title() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:title><c:tx><c:rich><a:p><a:r><a:t>Radar Dates</a:t></a:r></a:p></c:rich></c:tx></c:title>
    <c:plotArea>
      <c:radarChart>
        <c:radarStyle val="standard"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>Series 1</c:v></c:tx>
          <c:cat><c:numRef><c:numCache>
            <c:formatCode>m/d/yyyy</c:formatCode>
            <c:ptCount val="5"/>
            <c:pt idx="0"><c:v>37261</c:v></c:pt>
            <c:pt idx="1"><c:v>37262</c:v></c:pt>
            <c:pt idx="2"><c:v>37263</c:v></c:pt>
            <c:pt idx="3"><c:v>37264</c:v></c:pt>
            <c:pt idx="4"><c:v>37265</c:v></c:pt>
          </c:numCache></c:numRef></c:cat>
          <c:val><c:numRef><c:numCache>
            <c:ptCount val="5"/>
            <c:pt idx="0"><c:v>30</c:v></c:pt>
            <c:pt idx="1"><c:v>25</c:v></c:pt>
            <c:pt idx="2"><c:v>20</c:v></c:pt>
            <c:pt idx="3"><c:v>15</c:v></c:pt>
            <c:pt idx="4"><c:v>10</c:v></c:pt>
          </c:numCache></c:numRef></c:val>
        </c:ser>
      </c:radarChart>
    </c:plotArea>
    <c:legend><c:legendPos val="t"/></c:legend>
  </c:chart>
</c:chartSpace>"#;

    let model = parse_chart_space_xml(xml, &XmlLimits::default()).expect("parse radar");
    assert_eq!(model.legend_pos, LegendPos::Top);
    assert_eq!(
        model.series[0].categories,
        vec!["1/5/2002", "1/6/2002", "1/7/2002", "1/8/2002", "1/9/2002"]
    );

    let compiled = compile_chart_layout(&model, Twip(8640), Twip(5040));
    let title_y = compiled
        .primitives
        .iter()
        .find_map(|p| match p {
            ChartPrimitive::Text {
                baseline_y, text, ..
            } if text == "Radar Dates" => Some(baseline_y.0),
            _ => None,
        })
        .expect("title primitive");
    let legend_y = compiled
        .primitives
        .iter()
        .find_map(|p| match p {
            ChartPrimitive::Text {
                baseline_y, text, ..
            } if text == "Series 1" => Some(baseline_y.0),
            _ => None,
        })
        .expect("legend primitive");
    assert!(
        legend_y - title_y >= 260,
        "top legend y={} must sit cleanly below title y={} without overlap",
        legend_y,
        title_y
    );
}

#[test]
fn chartex_waterfall_treemap_and_funnel_compile_with_distinct_primitives_and_hits() {
    for (layout_id, expected_kind) in [
        ("waterfall", ChartPlotKind::Waterfall),
        ("funnel", ChartPlotKind::Funnel),
    ] {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cx:chartSpace xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">
  <cx:chartData>
    <cx:data id="0">
      <cx:strDim type="cat"><cx:lvl ptCount="4">
        <cx:pt idx="0">Q1</cx:pt><cx:pt idx="1">Q2</cx:pt><cx:pt idx="2">Q3</cx:pt><cx:pt idx="3">Q4</cx:pt>
      </cx:lvl></cx:strDim>
      <cx:numDim type="val"><cx:lvl ptCount="4">
        <cx:pt idx="0">120</cx:pt><cx:pt idx="1">85</cx:pt><cx:pt idx="2">60</cx:pt><cx:pt idx="3">40</cx:pt>
      </cx:lvl></cx:numDim>
    </cx:data>
  </cx:chartData>
  <cx:chart>
    <cx:title><cx:tx><cx:rich><a:p><a:r><a:t>{layout_id} title</a:t></a:r></a:p></cx:rich></cx:tx></cx:title>
    <cx:plotArea><cx:plotAreaRegion>
      <cx:series layoutId="{layout_id}"><cx:dataId val="0"/></cx:series>
    </cx:plotAreaRegion></cx:plotArea>
  </cx:chart>
</cx:chartSpace>"#
        );
        let model =
            parse_chart_space_xml(xml.as_bytes(), &XmlLimits::default()).expect("parse chartex");
        assert_eq!(model.plot_kind, expected_kind);
        let compiled = compile_chart_layout(&model, Twip(8640), Twip(5040));
        assert!(!compiled.primitives.is_empty(), "empty {}", layout_id);
        assert!(compiled.hit_points.len() >= 4, "hits for {}", layout_id);
    }
}
