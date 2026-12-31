<?php

use Illuminate\Http\Request;
use Illuminate\Support\Facades\Route;

Route::get('/orders/{id}', fn (int $id) => ['id' => $id, 'status' => 'paid', 'total' => 4990])
    ->whereNumber('id');

Route::post('/orders/{id}/items', function (Request $request, int $id) {
    $item = $request->validate([
        'name' => 'required|string|min:2',
        'email' => 'required|email',
        'quantity' => 'required|integer|min:1',
    ]);

    return response()->json(['order' => $id, ...$item], 201);
})->whereNumber('id');
