import XCTest

final class ItemNavigationUITests: XCTestCase {
    @MainActor
    func testCreatingEditingAndDeletingRefreshesItemsWhileMediaCanFail() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments.append("--wardrobe-ui-fixture")
        app.launch()

        let itemsTab = app.tabBars.buttons["Items"]
        XCTAssertTrue(itemsTab.waitForExistence(timeout: 10))
        itemsTab.tap()

        let seedRow = app.buttons["items.row.seed-item"]
        XCTAssertTrue(seedRow.waitForExistence(timeout: 10))
        assertRow(seedRow, shows: "Fixture Linen Jacket")

        app.buttons["items.add"].tap()
        let newName = app.textFields["item.create.name"]
        XCTAssertTrue(
            waitForVisibleField(newName, in: app),
            "Create Item should expose its name field below the suggestion controls"
        )
        newName.tap()
        newName.typeText("Fixture Cotton Shirt")
        app.buttons["item.create.submit"].tap()
        XCTAssertTrue(app.navigationBars["Create Item"].waitForNonExistence(timeout: 10))
        let createdRow = app.buttons["items.row.created-item-1"]
        XCTAssertTrue(createdRow.waitForExistence(timeout: 10))
        assertRow(createdRow, shows: "Fixture Cotton Shirt")

        seedRow.tap()
        let detailName = app.staticTexts["item.detail.name"]
        XCTAssertTrue(detailName.waitForExistence(timeout: 10))
        XCTAssertTrue(detailName.label.contains("Fixture Linen Jacket"))
        let mediaError = app.staticTexts["item.detail.media-error"]
        XCTAssertTrue(waitForVisibleField(mediaError, in: app))
        XCTAssertTrue(mediaError.label.contains("The fixture media is temporarily unavailable."))
        XCTAssertTrue(app.buttons["item.detail.edit"].exists, "The item actions must survive a media failure")
        for _ in 0..<6 {
            if detailName.exists && detailName.isHittable { break }
            app.swipeDown()
        }
        XCTAssertTrue(detailName.label.contains("Fixture Linen Jacket"))

        app.buttons["item.detail.edit"].tap()
        let editedName = app.textFields["item.edit.name"]
        XCTAssertTrue(editedName.waitForExistence(timeout: 10))
        editedName.tap()
        let originalName = try XCTUnwrap(editedName.value as? String)
        editedName.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: originalName.count))
        editedName.typeText("Fixture Linen Coat")
        app.buttons["item.edit.submit"].tap()
        XCTAssertTrue(app.navigationBars["Edit Item"].waitForNonExistence(timeout: 10))
        XCTAssertTrue(app.navigationBars["Item Detail"].waitForExistence(timeout: 10))
        app.navigationBars["Item Detail"].buttons["Items"].tap()
        XCTAssertTrue(seedRow.waitForExistence(timeout: 10))
        assertRow(seedRow, shows: "Fixture Linen Coat")

        seedRow.tap()
        XCTAssertTrue(app.buttons["item.detail.delete"].waitForExistence(timeout: 10))
        app.buttons["item.detail.delete"].tap()
        let confirmDelete = app.buttons.matching(identifier: "item.detail.confirm-delete")
            .matching(NSPredicate(format: "label == %@", "Delete Item")).firstMatch
        XCTAssertTrue(confirmDelete.waitForExistence(timeout: 10))
        confirmDelete.tap()
        XCTAssertTrue(createdRow.waitForExistence(timeout: 10))
        XCTAssertTrue(seedRow.waitForNonExistence(timeout: 10))
        assertRow(createdRow, shows: "Fixture Cotton Shirt")
    }

    @MainActor
    private func assertRow(
        _ row: XCUIElement, shows name: String, file: StaticString = #filePath, line: UInt = #line
    ) {
        XCTAssertTrue(row.label.contains(name) || row.staticTexts[name].exists, file: file, line: line)
    }

    @MainActor
    private func waitForVisibleField(_ element: XCUIElement, in app: XCUIApplication) -> Bool {
        for _ in 0..<6 {
            if element.exists && element.isHittable { return true }
            app.swipeUp()
        }
        return element.isHittable
    }
}
